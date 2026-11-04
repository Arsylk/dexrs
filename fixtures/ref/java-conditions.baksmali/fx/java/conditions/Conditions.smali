.class public Lfx/java/conditions/Conditions;
.super Ljava/lang/Object;
.source "Conditions.java"


# static fields
.field public static sflag:Z


# instance fields
.field public flag:Z


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 4
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static and(II)Z
    .registers 3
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

    .line 148
    if-lez p0, :cond_0

    if-lez p1, :cond_0

    const/4 v0, 0x1

    goto :goto_0

    :cond_0
    const/4 v0, 0x0

    :goto_0
    return v0
.end method

.method public static bucket(I)Ljava/lang/String;
    .registers 2
    .param p0, "x"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    .line 212
    const/16 v0, 0xa

    if-ge p0, v0, :cond_0

    .line 213
    const-string v0, "small"

    return-object v0

    .line 214
    :cond_0
    const/16 v0, 0x64

    if-ge p0, v0, :cond_1

    .line 215
    const-string v0, "medium"

    return-object v0

    .line 216
    :cond_1
    const/16 v0, 0x3e8

    if-ge p0, v0, :cond_2

    .line 217
    const-string v0, "large"

    return-object v0

    .line 219
    :cond_2
    const-string v0, "huge"

    return-object v0
.end method

.method public static compareCompares(III)Z
    .registers 7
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

    .line 185
    const/4 v0, 0x1

    const/4 v1, 0x0

    if-ge p0, p1, :cond_0

    move v2, v0

    goto :goto_0

    :cond_0
    move v2, v1

    :goto_0
    if-ge p1, p2, :cond_1

    move v3, v0

    goto :goto_1

    :cond_1
    move v3, v1

    :goto_1
    if-ne v2, v3, :cond_2

    goto :goto_2

    :cond_2
    move v0, v1

    :goto_2
    return v0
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

    .line 247
    cmpg-double v0, p0, p2

    if-gtz v0, :cond_0

    .line 248
    const/4 v0, -0x1

    return v0

    .line 249
    :cond_0
    cmpl-double v0, p0, p2

    if-ltz v0, :cond_1

    .line 250
    const/4 v0, 0x1

    return v0

    .line 252
    :cond_1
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

    .line 235
    cmpg-float v0, p0, p1

    if-gez v0, :cond_0

    .line 236
    const/4 v0, -0x1

    return v0

    .line 237
    :cond_0
    cmpl-float v0, p0, p1

    if-lez v0, :cond_1

    .line 238
    const/4 v0, 0x1

    return v0

    .line 239
    :cond_1
    cmpl-float v0, p0, p1

    if-nez v0, :cond_2

    .line 240
    const/4 v0, 0x0

    return v0

    .line 242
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

    .line 225
    cmp-long v0, p0, p2

    if-gez v0, :cond_0

    .line 226
    const/4 v0, -0x1

    return v0

    .line 227
    :cond_0
    cmp-long v0, p0, p2

    if-lez v0, :cond_1

    .line 228
    const/4 v0, 0x1

    return v0

    .line 230
    :cond_1
    const/4 v0, 0x0

    return v0
.end method

.method public static eager(ZZZ)Z
    .registers 5
    .param p0, "a"    # Z
    .param p1, "b"    # Z
    .param p2, "c"    # Z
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

    .line 180
    and-int v0, p0, p1

    xor-int v1, p1, p2

    or-int/2addr v0, v1

    return v0
.end method

.method public static guarded(Ljava/lang/String;I)I
    .registers 3
    .param p0, "s"    # Ljava/lang/String;
    .param p1, "n"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "s",
            "n"
        }
    .end annotation

    .line 158
    if-eqz p0, :cond_0

    invoke-virtual {p0}, Ljava/lang/String;->length()I

    move-result v0

    if-le v0, p1, :cond_0

    .line 159
    const/4 v0, 0x1

    return v0

    .line 161
    :cond_0
    if-eqz p0, :cond_2

    invoke-virtual {p0}, Ljava/lang/String;->isEmpty()Z

    move-result v0

    if-eqz v0, :cond_1

    goto :goto_0

    .line 164
    :cond_1
    const/4 v0, 0x3

    return v0

    .line 162
    :cond_2
    :goto_0
    const/4 v0, 0x2

    return v0
.end method

.method public static ifEq(II)I
    .registers 3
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

    .line 11
    if-ne p0, p1, :cond_0

    .line 12
    const/4 v0, 0x1

    return v0

    .line 14
    :cond_0
    const/4 v0, 0x0

    return v0
.end method

.method public static ifEqz(I)I
    .registers 2
    .param p0, "a"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "a"
        }
    .end annotation

    .line 56
    if-nez p0, :cond_0

    .line 57
    const/4 v0, 0x1

    return v0

    .line 59
    :cond_0
    const/4 v0, 0x0

    return v0
.end method

.method public static ifGe(II)I
    .registers 3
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

    .line 33
    if-lt p0, p1, :cond_0

    .line 34
    const/4 v0, 0x1

    return v0

    .line 36
    :cond_0
    const/4 v0, 0x0

    return v0
.end method

.method public static ifGez(I)I
    .registers 2
    .param p0, "a"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "a"
        }
    .end annotation

    .line 78
    if-ltz p0, :cond_0

    .line 79
    const/4 v0, 0x1

    return v0

    .line 81
    :cond_0
    const/4 v0, 0x0

    return v0
.end method

.method public static ifGt(II)I
    .registers 3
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

    .line 41
    if-le p0, p1, :cond_0

    .line 42
    const/4 v0, 0x1

    return v0

    .line 44
    :cond_0
    const/4 v0, 0x0

    return v0
.end method

.method public static ifGtz(I)I
    .registers 2
    .param p0, "a"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "a"
        }
    .end annotation

    .line 85
    if-lez p0, :cond_0

    .line 86
    const/4 v0, 0x1

    return v0

    .line 88
    :cond_0
    const/4 v0, 0x0

    return v0
.end method

.method public static ifLe(II)I
    .registers 3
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

    .line 48
    if-gt p0, p1, :cond_0

    .line 49
    const/4 v0, 0x1

    return v0

    .line 51
    :cond_0
    const/4 v0, 0x0

    return v0
.end method

.method public static ifLez(I)I
    .registers 2
    .param p0, "a"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "a"
        }
    .end annotation

    .line 92
    if-gtz p0, :cond_0

    .line 93
    const/4 v0, 0x1

    return v0

    .line 95
    :cond_0
    const/4 v0, 0x0

    return v0
.end method

.method public static ifLt(II)I
    .registers 3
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

    .line 26
    if-ge p0, p1, :cond_0

    .line 27
    const/4 v0, 0x1

    return v0

    .line 29
    :cond_0
    const/4 v0, 0x0

    return v0
.end method

.method public static ifLtz(I)I
    .registers 2
    .param p0, "a"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "a"
        }
    .end annotation

    .line 71
    if-gez p0, :cond_0

    .line 72
    const/4 v0, 0x1

    return v0

    .line 74
    :cond_0
    const/4 v0, 0x0

    return v0
.end method

.method public static ifNe(II)I
    .registers 3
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

    .line 18
    if-eq p0, p1, :cond_0

    .line 19
    const/4 v0, 0x1

    return v0

    .line 21
    :cond_0
    const/4 v0, 0x0

    return v0
.end method

.method public static ifNez(I)I
    .registers 2
    .param p0, "a"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "a"
        }
    .end annotation

    .line 63
    if-eqz p0, :cond_0

    .line 64
    const/4 v0, 0x1

    return v0

    .line 66
    :cond_0
    const/4 v0, 0x0

    return v0
.end method

.method public static isNull(Ljava/lang/Object;)Z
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

    .line 100
    if-nez p0, :cond_0

    const/4 v0, 0x1

    goto :goto_0

    :cond_0
    const/4 v0, 0x0

    :goto_0
    return v0
.end method

.method public static max(II)I
    .registers 3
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

    .line 128
    if-le p0, p1, :cond_0

    move v0, p0

    goto :goto_0

    :cond_0
    move v0, p1

    :goto_0
    return v0
.end method

.method public static mixed(ZZZ)I
    .registers 4
    .param p0, "a"    # Z
    .param p1, "b"    # Z
    .param p2, "c"    # Z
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

    .line 169
    if-eqz p0, :cond_0

    if-nez p1, :cond_1

    :cond_0
    if-nez p0, :cond_2

    if-eqz p2, :cond_2

    .line 170
    :cond_1
    const/4 v0, 0x1

    return v0

    .line 172
    :cond_2
    if-nez p0, :cond_5

    if-eqz p1, :cond_3

    if-eqz p2, :cond_5

    :cond_3
    if-nez p1, :cond_4

    if-eqz p2, :cond_4

    goto :goto_0

    .line 175
    :cond_4
    const/4 v0, 0x0

    return v0

    .line 173
    :cond_5
    :goto_0
    const/4 v0, 0x2

    return v0
.end method

.method public static narrow(CB)Z
    .registers 3
    .param p0, "c"    # C
    .param p1, "b"    # B
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "c",
            "b"
        }
    .end annotation

    .line 257
    if-le p0, p1, :cond_0

    const/16 v0, 0x78

    if-eq p0, v0, :cond_0

    const/4 v0, 0x1

    goto :goto_0

    :cond_0
    const/4 v0, 0x0

    :goto_0
    return v0
.end method

.method public static nested(III)I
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

    .line 190
    if-lez p0, :cond_2

    .line 191
    if-lez p1, :cond_1

    .line 192
    if-lez p2, :cond_0

    .line 193
    const/4 v0, 0x7

    return v0

    .line 195
    :cond_0
    const/4 v0, 0x6

    return v0

    .line 198
    :cond_1
    const/4 v0, 0x4

    return v0

    .line 200
    :cond_2
    if-lez p1, :cond_3

    .line 201
    const/4 v0, 0x2

    return v0

    .line 203
    :cond_3
    if-lez p2, :cond_4

    .line 204
    const/4 v0, 0x1

    return v0

    .line 206
    :cond_4
    const/4 v0, 0x0

    return v0
.end method

.method public static notNull(Ljava/lang/Object;)Z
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

    .line 104
    if-eqz p0, :cond_0

    const/4 v0, 0x1

    goto :goto_0

    :cond_0
    const/4 v0, 0x0

    :goto_0
    return v0
.end method

.method public static or(II)Z
    .registers 3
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

    .line 153
    if-gtz p0, :cond_1

    if-lez p1, :cond_0

    goto :goto_0

    :cond_0
    const/4 v0, 0x0

    goto :goto_1

    :cond_1
    :goto_0
    const/4 v0, 0x1

    :goto_1
    return v0
.end method

.method public static pick(ZLjava/lang/String;Ljava/lang/String;)Ljava/lang/String;
    .registers 4
    .param p0, "f"    # Z
    .param p1, "a"    # Ljava/lang/String;
    .param p2, "b"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "f",
            "a",
            "b"
        }
    .end annotation

    .line 133
    if-eqz p0, :cond_0

    move-object v0, p1

    goto :goto_0

    :cond_0
    move-object v0, p2

    :goto_0
    return-object v0
.end method

.method public static same(Ljava/lang/Object;Ljava/lang/Object;)Z
    .registers 3
    .param p0, "a"    # Ljava/lang/Object;
    .param p1, "b"    # Ljava/lang/Object;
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

    .line 109
    if-ne p0, p1, :cond_0

    const/4 v0, 0x1

    goto :goto_0

    :cond_0
    const/4 v0, 0x0

    :goto_0
    return v0
.end method

.method public static sideEffects([IZZ)I
    .registers 7
    .param p0, "counter"    # [I
    .param p1, "a"    # Z
    .param p2, "b"    # Z
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "counter",
            "a",
            "b"
        }
    .end annotation

    .line 279
    const/4 v0, 0x0

    const/4 v1, 0x1

    if-eqz p1, :cond_0

    aget v2, p0, v0

    add-int/lit8 v3, v2, 0x1

    aput v3, p0, v0

    if-lez v2, :cond_0

    .line 280
    return v1

    .line 282
    :cond_0
    if-nez p2, :cond_2

    aget v2, p0, v1

    add-int/lit8 v3, v2, -0x1

    aput v3, p0, v1

    if-gez v2, :cond_1

    goto :goto_0

    .line 285
    :cond_1
    return v0

    .line 283
    :cond_2
    :goto_0
    const/4 v0, 0x2

    return v0
.end method

.method public static sign(I)I
    .registers 2
    .param p0, "a"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "a"
        }
    .end annotation

    .line 138
    if-gez p0, :cond_0

    const/4 v0, -0x1

    goto :goto_0

    :cond_0
    if-nez p0, :cond_1

    const/4 v0, 0x0

    goto :goto_0

    :cond_1
    const/4 v0, 0x1

    :goto_0
    return v0
.end method

.method public static ternaryWide(ZJJ)J
    .registers 9
    .param p0, "f"    # Z
    .param p1, "a"    # J
    .param p3, "b"    # J
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "f",
            "a",
            "b"
        }
    .end annotation

    .line 143
    if-eqz p0, :cond_0

    move-wide v0, p1

    goto :goto_0

    :cond_0
    move-wide v0, p3

    :goto_0
    if-eqz p0, :cond_1

    move-wide v2, p3

    goto :goto_1

    :cond_1
    move-wide v2, p1

    :goto_1
    invoke-static {v0, v1, v2, v3}, Ljava/lang/Math;->max(JJ)J

    move-result-wide v0

    return-wide v0
.end method

.method public static typeTest(Ljava/lang/Object;)I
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

    .line 290
    instance-of v0, p0, Ljava/lang/String;

    if-eqz v0, :cond_0

    .line 291
    move-object v0, p0

    check-cast v0, Ljava/lang/String;

    invoke-virtual {v0}, Ljava/lang/String;->length()I

    move-result v0

    return v0

    .line 292
    :cond_0
    instance-of v0, p0, Ljava/lang/Integer;

    if-eqz v0, :cond_1

    .line 293
    move-object v0, p0

    check-cast v0, Ljava/lang/Integer;

    invoke-virtual {v0}, Ljava/lang/Integer;->intValue()I

    move-result v0

    return v0

    .line 295
    :cond_1
    const/4 v0, -0x1

    return v0
.end method

.method public static viaLocal(II)I
    .registers 5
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

    .line 262
    const/4 v0, 0x0

    const/4 v1, 0x1

    if-ge p0, p1, :cond_0

    move v2, v1

    goto :goto_0

    :cond_0
    move v2, v0

    .line 263
    .local v2, "lt":Z
    :goto_0
    if-ne p0, p1, :cond_1

    move v0, v1

    .line 264
    .local v0, "eq":Z
    :cond_1
    const/4 v1, 0x0

    .line 265
    .local v1, "r":I
    if-eqz v2, :cond_2

    .line 266
    add-int/lit8 v1, v1, 0x1

    .line 268
    :cond_2
    if-eqz v0, :cond_3

    .line 269
    add-int/lit8 v1, v1, 0x2

    .line 271
    :cond_3
    if-nez v2, :cond_4

    if-nez v0, :cond_4

    .line 272
    add-int/lit8 v1, v1, 0x4

    .line 274
    :cond_4
    return v1
.end method


# virtual methods
.method public booleans(Z)I
    .registers 3
    .param p1, "b"    # Z
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "b"
        }
    .end annotation

    .line 114
    if-eqz p1, :cond_0

    .line 115
    const/4 v0, 0x1

    return v0

    .line 117
    :cond_0
    iget-boolean v0, p0, Lfx/java/conditions/Conditions;->flag:Z

    if-nez v0, :cond_1

    .line 118
    const/4 v0, 0x2

    return v0

    .line 120
    :cond_1
    sget-boolean v0, Lfx/java/conditions/Conditions;->sflag:Z

    if-eqz v0, :cond_2

    .line 121
    const/4 v0, 0x3

    return v0

    .line 123
    :cond_2
    const/4 v0, 0x0

    return v0
.end method
