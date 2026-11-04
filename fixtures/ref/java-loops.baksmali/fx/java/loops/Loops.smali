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
    .param p0, "xs"    # [I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "xs"
        }
    .end annotation

    .line 117
    const/4 v0, 0x0

    .line 118
    .local v0, "i":I
    const/4 v1, 0x0

    .line 120
    .local v1, "sum":I
    :cond_0
    array-length v2, p0

    if-lt v0, v2, :cond_1

    .line 121
    goto :goto_0

    .line 123
    :cond_1
    aget v2, p0, v0

    add-int/2addr v1, v2

    .line 124
    add-int/lit8 v0, v0, 0x1

    .line 125
    const/16 v2, 0x3e8

    if-le v1, v2, :cond_0

    .line 126
    nop

    .line 129
    :goto_0
    return v1
.end method

.method public static collatz(I)I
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

    .line 37
    const/4 v0, 0x0

    .line 38
    .local v0, "steps":I
    :goto_0
    const/4 v1, 0x1

    if-eq p0, v1, :cond_1

    .line 39
    and-int/lit8 v2, p0, 0x1

    if-nez v2, :cond_0

    .line 40
    div-int/lit8 p0, p0, 0x2

    goto :goto_1

    .line 42
    :cond_0
    mul-int/lit8 v2, p0, 0x3

    add-int/2addr v2, v1

    move p0, v2

    .line 44
    :goto_1
    add-int/lit8 v0, v0, 0x1

    goto :goto_0

    .line 46
    :cond_1
    return v0
.end method

.method public static contains([II)Z
    .registers 6
    .param p0, "xs"    # [I
    .param p1, "v"    # I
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

    .line 176
    .local v3, "x":I
    if-ne v3, p1, :cond_0

    .line 177
    const/4 v0, 0x1

    return v0

    .line 175
    .end local v3    # "x":I
    :cond_0
    add-int/lit8 v2, v2, 0x1

    goto :goto_0

    .line 180
    :cond_1
    return v1
.end method

.method public static countDown(I)I
    .registers 3
    .param p0, "n"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    .line 19
    const/4 v0, 0x0

    .line 20
    .local v0, "steps":I
    move v1, p0

    .local v1, "i":I
    :goto_0
    if-lez v1, :cond_0

    .line 21
    add-int/lit8 v0, v0, 0x1

    .line 20
    add-int/lit8 v1, v1, -0x3

    goto :goto_0

    .line 23
    .end local v1    # "i":I
    :cond_0
    return v0
.end method

.method public static digits(I)I
    .registers 2
    .param p0, "n"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    .line 51
    const/4 v0, 0x0

    .line 53
    .local v0, "count":I
    :cond_0
    div-int/lit8 p0, p0, 0xa

    .line 54
    add-int/lit8 v0, v0, 0x1

    .line 55
    if-nez p0, :cond_0

    .line 56
    return v0
.end method

.method public static doWhileExits(I)I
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

    .line 185
    const/4 v0, 0x0

    .line 186
    .local v0, "i":I
    const/4 v1, 0x0

    .line 188
    .local v1, "acc":I
    :cond_0
    add-int/lit8 v0, v0, 0x1

    .line 189
    rem-int/lit8 v2, v0, 0x3

    if-nez v2, :cond_1

    .line 190
    goto :goto_0

    .line 192
    :cond_1
    const/16 v2, 0x32

    if-le v1, v2, :cond_2

    .line 193
    goto :goto_1

    .line 195
    :cond_2
    add-int/2addr v1, v0

    .line 196
    :goto_0
    if-lt v0, p0, :cond_0

    .line 197
    :goto_1
    return v1
.end method

.method public static findPair([[II)I
    .registers 6
    .param p0, "grid"    # [[I
    .param p1, "target"    # I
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

    .line 76
    const/4 v0, 0x0

    .line 78
    .local v0, "hits":I
    const/4 v1, 0x0

    .local v1, "i":I
    :goto_0
    array-length v2, p0

    if-ge v1, v2, :cond_2

    .line 79
    const/4 v2, 0x0

    .local v2, "j":I
    :goto_1
    aget-object v3, p0, v1

    array-length v3, v3

    if-ge v2, v3, :cond_1

    .line 80
    aget-object v3, p0, v1

    aget v3, v3, v2

    if-ne v3, p1, :cond_0

    .line 81
    mul-int/lit8 v3, v1, 0x64

    add-int v0, v3, v2

    .line 82
    goto :goto_2

    .line 79
    :cond_0
    add-int/lit8 v2, v2, 0x1

    goto :goto_1

    .line 78
    .end local v2    # "j":I
    :cond_1
    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    .line 86
    .end local v1    # "i":I
    :cond_2
    :goto_2
    return v0
.end method

.method public static firstNegativeIndex([I)I
    .registers 4
    .param p0, "xs"    # [I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "xs"
        }
    .end annotation

    .line 61
    const/4 v0, -0x1

    .line 62
    .local v0, "found":I
    const/4 v1, 0x0

    .local v1, "i":I
    :goto_0
    array-length v2, p0

    if-ge v1, v2, :cond_2

    .line 63
    aget v2, p0, v1

    if-nez v2, :cond_0

    .line 64
    goto :goto_1

    .line 66
    :cond_0
    aget v2, p0, v1

    if-gez v2, :cond_1

    .line 67
    move v0, v1

    .line 68
    goto :goto_2

    .line 62
    :cond_1
    :goto_1
    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    .line 71
    .end local v1    # "i":I
    :cond_2
    :goto_2
    return v0
.end method

.method public static lastIndexBelow([II)I
    .registers 4
    .param p0, "xs"    # [I
    .param p1, "limit"    # I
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

    .line 203
    const/4 v0, 0x0

    .local v0, "i":I
    :goto_0
    array-length v1, p0

    if-ge v0, v1, :cond_1

    .line 204
    aget v1, p0, v0

    if-lt v1, p1, :cond_0

    .line 205
    goto :goto_1

    .line 203
    :cond_0
    add-int/lit8 v0, v0, 0x1

    goto :goto_0

    .line 208
    :cond_1
    :goto_1
    return v0
.end method

.method public static loopUntilReturn(I)I
    .registers 4
    .param p0, "seed"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "seed"
        }
    .end annotation

    .line 106
    move v0, p0

    .line 108
    .local v0, "x":I
    :cond_0
    const v1, 0x41c64e6d

    mul-int/2addr v1, v0

    add-int/lit16 v1, v1, 0x3039

    const v2, 0x7fffffff

    and-int v0, v1, v2

    .line 109
    rem-int/lit8 v1, v0, 0x61

    if-nez v1, :cond_0

    .line 110
    return v0
.end method

.method public static rowsWithoutZero([[I)I
    .registers 9
    .param p0, "grid"    # [[I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "grid"
        }
    .end annotation

    .line 91
    const/4 v0, 0x0

    .line 93
    .local v0, "rows":I
    array-length v1, p0

    const/4 v2, 0x0

    move v3, v2

    :goto_0
    if-ge v3, v1, :cond_2

    aget-object v4, p0, v3

    .line 94
    .local v4, "row":[I
    array-length v5, v4

    move v6, v2

    :goto_1
    if-ge v6, v5, :cond_1

    aget v7, v4, v6

    .line 95
    .local v7, "v":I
    if-nez v7, :cond_0

    .line 96
    goto :goto_2

    .line 94
    .end local v7    # "v":I
    :cond_0
    add-int/lit8 v6, v6, 0x1

    goto :goto_1

    .line 99
    :cond_1
    add-int/lit8 v0, v0, 0x1

    .line 93
    .end local v4    # "row":[I
    :goto_2
    add-int/lit8 v3, v3, 0x1

    goto :goto_0

    .line 101
    :cond_2
    return v0
.end method

.method public static scan([II)I
    .registers 5
    .param p0, "xs"    # [I
    .param p1, "limit"    # I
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

    .line 165
    const/4 v0, 0x0

    .line 166
    .local v0, "i":I
    const/4 v1, 0x0

    .line 167
    .local v1, "acc":I
    :goto_0
    array-length v2, p0

    if-ge v0, v2, :cond_1

    add-int/lit8 v2, v0, 0x1

    .end local v0    # "i":I
    .local v2, "i":I
    aget v0, p0, v0

    add-int/2addr v0, v1

    move v1, v0

    if-ge v0, p1, :cond_0

    move v0, v2

    goto :goto_0

    :cond_0
    move v0, v2

    .line 170
    .end local v2    # "i":I
    .restart local v0    # "i":I
    :cond_1
    return v1
.end method

.method public static searchGrid([[I)I
    .registers 9
    .param p0, "grid"    # [[I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "grid"
        }
    .end annotation

    .line 222
    const/4 v0, 0x0

    .line 225
    .local v0, "r":I
    :cond_0
    array-length v1, p0

    const/4 v2, 0x0

    move v3, v2

    :goto_0
    if-ge v3, v1, :cond_3

    aget-object v4, p0, v3

    .line 226
    .local v4, "row":[I
    array-length v5, v4

    move v6, v2

    :goto_1
    if-ge v6, v5, :cond_2

    aget v7, v4, v6

    .line 227
    .local v7, "v":I
    if-gez v7, :cond_1

    .line 228
    goto :goto_2

    .line 230
    :cond_1
    add-int/2addr v0, v7

    .line 226
    .end local v7    # "v":I
    add-int/lit8 v6, v6, 0x1

    goto :goto_1

    .line 225
    .end local v4    # "row":[I
    :cond_2
    add-int/lit8 v3, v3, 0x1

    goto :goto_0

    .line 233
    :cond_3
    const/16 v1, 0x2710

    if-le v0, v1, :cond_0

    .line 234
    nop

    .line 237
    :goto_2
    return v0
.end method

.method public static series(J)D
    .registers 10
    .param p0, "terms"    # J
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "terms"
        }
    .end annotation

    .line 213
    const-wide/16 v0, 0x0

    .line 214
    .local v0, "acc":D
    const-wide/16 v2, 0x1

    .local v2, "k":J
    :goto_0
    cmp-long v4, v2, p0

    if-gtz v4, :cond_0

    .line 215
    mul-long v4, v2, v2

    long-to-double v4, v4

    const-wide/high16 v6, 0x3ff0000000000000L    # 1.0

    div-double/2addr v6, v4

    add-double/2addr v0, v6

    .line 214
    const-wide/16 v4, 0x1

    add-long/2addr v2, v4

    goto :goto_0

    .line 217
    .end local v2    # "k":J
    :cond_0
    return-wide v0
.end method

.method public static sumTo(I)I
    .registers 3
    .param p0, "n"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    .line 10
    const/4 v0, 0x0

    .line 11
    .local v0, "s":I
    const/4 v1, 0x1

    .local v1, "i":I
    :goto_0
    if-gt v1, p0, :cond_0

    .line 12
    add-int/2addr v0, v1

    .line 11
    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    .line 14
    .end local v1    # "i":I
    :cond_0
    return v0
.end method

.method public static total(Ljava/util/List;)I
    .registers 4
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

    .line 134
    .local p0, "xs":Ljava/util/List;, "Ljava/util/List<Ljava/lang/Integer;>;"
    const/4 v0, 0x0

    .line 135
    .local v0, "t":I
    invoke-interface {p0}, Ljava/util/List;->iterator()Ljava/util/Iterator;

    move-result-object v1

    :goto_0
    invoke-interface {v1}, Ljava/util/Iterator;->hasNext()Z

    move-result v2

    if-eqz v2, :cond_0

    invoke-interface {v1}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v2

    check-cast v2, Ljava/lang/Integer;

    invoke-virtual {v2}, Ljava/lang/Integer;->intValue()I

    move-result v2

    .line 136
    .local v2, "x":I
    add-int/2addr v0, v2

    .line 137
    .end local v2    # "x":I
    goto :goto_0

    .line 138
    :cond_0
    return v0
.end method

.method public static totalLongs([J)J
    .registers 7
    .param p0, "xs"    # [J
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "xs"
        }
    .end annotation

    .line 143
    const-wide/16 v0, 0x0

    .line 144
    .local v0, "t":J
    array-length v2, p0

    const/4 v3, 0x0

    :goto_0
    if-ge v3, v2, :cond_0

    aget-wide v4, p0, v3

    .line 145
    .local v4, "x":J
    add-long/2addr v0, v4

    .line 144
    .end local v4    # "x":J
    add-int/lit8 v3, v3, 0x1

    goto :goto_0

    .line 147
    :cond_0
    return-wide v0
.end method

.method public static triangle(I)I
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

    .line 152
    const/4 v0, 0x0

    .line 153
    .local v0, "cells":I
    const/4 v1, 0x0

    .local v1, "i":I
    :goto_0
    if-ge v1, p0, :cond_1

    .line 154
    const/4 v2, 0x0

    .line 155
    .local v2, "j":I
    :goto_1
    if-gt v2, v1, :cond_0

    .line 156
    add-int/lit8 v0, v0, 0x1

    .line 157
    add-int/lit8 v2, v2, 0x1

    goto :goto_1

    .line 153
    .end local v2    # "j":I
    :cond_0
    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    .line 160
    .end local v1    # "i":I
    :cond_1
    return v0
.end method

.method public static twoVars(I)I
    .registers 5
    .param p0, "n"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    .line 28
    const/4 v0, 0x0

    .line 29
    .local v0, "acc":I
    const/4 v1, 0x0

    .local v1, "i":I
    move v2, p0

    .local v2, "j":I
    :goto_0
    if-ge v1, v2, :cond_0

    .line 30
    mul-int v3, v1, v2

    add-int/2addr v0, v3

    .line 29
    add-int/lit8 v1, v1, 0x1

    add-int/lit8 v2, v2, -0x1

    goto :goto_0

    .line 32
    .end local v1    # "i":I
    .end local v2    # "j":I
    :cond_0
    return v0
.end method
