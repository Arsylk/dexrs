.class public final Lfx/java/java17/Records;
.super Ljava/lang/Object;
.source "Records.java"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/java/java17/Records$Point;,
        Lfx/java/java17/Records$Mixed;,
        Lfx/java/java17/Records$Range;,
        Lfx/java/java17/Records$Name;,
        Lfx/java/java17/Records$Pair;,
        Lfx/java/java17/Records$Bag;,
        Lfx/java/java17/Records$Empty;,
        Lfx/java/java17/Records$Sized;
    }
.end annotation


# direct methods
.method private constructor <init>()V
    .registers 1

    .line 12
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static bagEquals(I)Z
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    add-int/lit8 v0, p0, 0x1

    add-int/lit8 v1, p0, 0x2

    .line 163
    filled-new-array {p0, v0, v1}, [I

    move-result-object v0

    .line 164
    new-instance v1, Lfx/java/java17/Records$Bag;

    invoke-direct {v1, v0}, Lfx/java/java17/Records$Bag;-><init>([I)V

    .line 165
    new-instance v2, Lfx/java/java17/Records$Bag;

    invoke-direct {v2, v0}, Lfx/java/java17/Records$Bag;-><init>([I)V

    invoke-virtual {v1, v2}, Lfx/java/java17/Records$Bag;->equals(Ljava/lang/Object;)Z

    move-result v2

    if-eqz v2, :cond_0

    new-instance v2, Lfx/java/java17/Records$Bag;

    invoke-virtual {v0}, [I->clone()Ljava/lang/Object;

    move-result-object v0

    check-cast v0, [I

    invoke-direct {v2, v0}, Lfx/java/java17/Records$Bag;-><init>([I)V

    invoke-virtual {v1, v2}, Lfx/java/java17/Records$Bag;->equals(Ljava/lang/Object;)Z

    move-result v0

    if-nez v0, :cond_0

    .line 166
    invoke-virtual {v1}, Lfx/java/java17/Records$Bag;->total()I

    move-result v0

    mul-int/lit8 p0, p0, 0x3

    add-int/lit8 p0, p0, 0x3

    if-ne v0, p0, :cond_0

    const/4 p0, 0x1

    return p0

    :cond_0
    const/4 p0, 0x0

    return p0
.end method

.method public static emptyRecord()Z
    .registers 2

    .line 170
    new-instance v0, Lfx/java/java17/Records$Empty;

    invoke-direct {v0}, Lfx/java/java17/Records$Empty;-><init>()V

    .line 171
    invoke-virtual {v0}, Lfx/java/java17/Records$Empty;->isEmpty()Z

    move-result v1

    if-eqz v1, :cond_0

    new-instance v1, Lfx/java/java17/Records$Empty;

    invoke-direct {v1}, Lfx/java/java17/Records$Empty;-><init>()V

    invoke-virtual {v0, v1}, Lfx/java/java17/Records$Empty;->equals(Ljava/lang/Object;)Z

    move-result v1

    if-eqz v1, :cond_0

    invoke-virtual {v0}, Lfx/java/java17/Records$Empty;->toString()Ljava/lang/String;

    move-result-object v0

    const-string v1, "Empty[]"

    invoke-virtual {v0, v1}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_0

    const/4 v0, 0x1

    return v0

    :cond_0
    const/4 v0, 0x0

    return v0
.end method

.method public static localRecord(II)Ljava/lang/String;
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

    .line 181
    new-instance v0, Lfx/java/java17/Records$1MinMax;

    if-ge p0, p1, :cond_0

    invoke-direct {v0, p0, p1}, Lfx/java/java17/Records$1MinMax;-><init>(II)V

    goto :goto_0

    :cond_0
    invoke-direct {v0, p1, p0}, Lfx/java/java17/Records$1MinMax;-><init>(II)V

    .line 182
    :goto_0
    invoke-static {v0}, Ljava/lang/String;->valueOf(Ljava/lang/Object;)Ljava/lang/String;

    move-result-object p0

    invoke-virtual {v0}, Lfx/java/java17/Records$1MinMax;->spread()I

    move-result p1

    new-instance v0, Ljava/lang/StringBuilder;

    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const-string p0, "="

    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v0, p1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public static mixedEquals(ID)Z
    .registers 19
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "i",
            "d"
        }
    .end annotation

    move/from16 v5, p0

    .line 134
    new-instance v0, Lfx/java/java17/Records$Mixed;

    const/4 v12, 0x1

    const/4 v13, 0x0

    if-lez v5, :cond_0

    move v1, v12

    goto :goto_0

    :cond_0
    move v1, v13

    :goto_0
    int-to-byte v2, v5

    int-to-short v3, v5

    int-to-char v4, v5

    int-to-long v6, v5

    const-wide/16 v8, 0x3

    mul-long/2addr v6, v8

    move-wide/from16 v9, p1

    double-to-float v8, v9

    new-instance v11, Ljava/lang/StringBuilder;

    const-string v14, "s"

    invoke-direct {v11, v14}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v11, v5}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v11}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v11

    invoke-direct/range {v0 .. v11}, Lfx/java/java17/Records$Mixed;-><init>(ZBSCIJFDLjava/lang/String;)V

    move-object v15, v0

    .line 135
    new-instance v0, Lfx/java/java17/Records$Mixed;

    if-lez v5, :cond_1

    move v1, v12

    goto :goto_1

    :cond_1
    move v1, v13

    :goto_1
    new-instance v9, Ljava/lang/StringBuilder;

    invoke-direct {v9, v14}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v9, v5}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v9}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v11

    move-wide/from16 v9, p1

    invoke-direct/range {v0 .. v11}, Lfx/java/java17/Records$Mixed;-><init>(ZBSCIJFDLjava/lang/String;)V

    .line 136
    invoke-virtual {v15, v0}, Lfx/java/java17/Records$Mixed;->equals(Ljava/lang/Object;)Z

    move-result v1

    if-eqz v1, :cond_2

    invoke-virtual {v15}, Lfx/java/java17/Records$Mixed;->hashCode()I

    move-result v1

    invoke-virtual {v0}, Lfx/java/java17/Records$Mixed;->hashCode()I

    move-result v0

    if-ne v1, v0, :cond_2

    return v12

    :cond_2
    return v13
.end method

.method public static mixedText(I)Ljava/lang/String;
    .registers 13
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "i"
        }
    .end annotation

    .line 140
    new-instance v0, Lfx/java/java17/Records$Mixed;

    const-wide/high16 v9, -0x8000000000000000L

    const/4 v11, 0x0

    const/4 v1, 0x1

    const/4 v2, 0x1

    const/4 v3, 0x2

    const/16 v4, 0x63

    const-wide/16 v6, 0x4

    const/high16 v8, 0x40b00000    # 5.5f

    move v5, p0

    invoke-direct/range {v0 .. v11}, Lfx/java/java17/Records$Mixed;-><init>(ZBSCIJFDLjava/lang/String;)V

    invoke-virtual {v0}, Lfx/java/java17/Records$Mixed;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public static nameText(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "first",
            "last"
        }
    .end annotation

    .line 152
    new-instance v0, Lfx/java/java17/Records$Name;

    invoke-direct {v0, p0, p1}, Lfx/java/java17/Records$Name;-><init>(Ljava/lang/String;Ljava/lang/String;)V

    .line 153
    invoke-virtual {v0}, Lfx/java/java17/Records$Name;->first()Ljava/lang/String;

    move-result-object p0

    invoke-virtual {v0}, Lfx/java/java17/Records$Name;->last()Ljava/lang/String;

    move-result-object p1

    invoke-static {v0}, Ljava/lang/String;->valueOf(Ljava/lang/Object;)Ljava/lang/String;

    move-result-object v0

    new-instance v1, Ljava/lang/StringBuilder;

    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const-string p0, "/"

    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public static pairSwap(Ljava/lang/String;I)Ljava/lang/String;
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

    .line 157
    new-instance v0, Lfx/java/java17/Records$Pair;

    invoke-static {p1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object p1

    invoke-direct {v0, p0, p1}, Lfx/java/java17/Records$Pair;-><init>(Ljava/lang/Object;Ljava/lang/Object;)V

    .line 158
    invoke-virtual {v0}, Lfx/java/java17/Records$Pair;->swap()Lfx/java/java17/Records$Pair;

    move-result-object p0

    .line 159
    invoke-virtual {p0}, Lfx/java/java17/Records$Pair;->first()Ljava/lang/Object;

    move-result-object p1

    invoke-static {p1}, Ljava/lang/String;->valueOf(Ljava/lang/Object;)Ljava/lang/String;

    move-result-object p1

    invoke-virtual {p0}, Lfx/java/java17/Records$Pair;->second()Ljava/lang/Object;

    move-result-object v0

    check-cast v0, Ljava/lang/String;

    invoke-static {p0}, Ljava/lang/String;->valueOf(Ljava/lang/Object;)Ljava/lang/String;

    move-result-object p0

    new-instance v1, Ljava/lang/StringBuilder;

    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v1, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const-string p1, ":"

    invoke-virtual {v1, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public static pointChain(I)I
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    .line 129
    new-instance v0, Lfx/java/java17/Records$Point;

    invoke-direct {v0, p0}, Lfx/java/java17/Records$Point;-><init>(I)V

    sget-object p0, Lfx/java/java17/Records$Point;->ORIGIN:Lfx/java/java17/Records$Point;

    invoke-virtual {v0, p0}, Lfx/java/java17/Records$Point;->plus(Lfx/java/java17/Records$Point;)Lfx/java/java17/Records$Point;

    move-result-object p0

    new-instance v0, Lfx/java/java17/Records$Point;

    const/4 v1, 0x1

    const/4 v2, 0x2

    invoke-direct {v0, v1, v2}, Lfx/java/java17/Records$Point;-><init>(II)V

    invoke-virtual {p0, v0}, Lfx/java/java17/Records$Point;->plus(Lfx/java/java17/Records$Point;)Lfx/java/java17/Records$Point;

    move-result-object p0

    invoke-virtual {p0}, Lfx/java/java17/Records$Point;->manhattan()I

    move-result p0

    return p0
.end method

.method public static pointEquals(IIII)Z
    .registers 5
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "x",
            "y",
            "u",
            "v"
        }
    .end annotation

    .line 121
    new-instance v0, Lfx/java/java17/Records$Point;

    invoke-direct {v0, p0, p1}, Lfx/java/java17/Records$Point;-><init>(II)V

    new-instance p0, Lfx/java/java17/Records$Point;

    invoke-direct {p0, p2, p3}, Lfx/java/java17/Records$Point;-><init>(II)V

    invoke-virtual {v0, p0}, Lfx/java/java17/Records$Point;->equals(Ljava/lang/Object;)Z

    move-result p0

    return p0
.end method

.method public static pointHash(II)I
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "x",
            "y"
        }
    .end annotation

    .line 125
    invoke-static {p0, p1}, Lfx/java/java17/Records$Point;->of(II)Lfx/java/java17/Records$Point;

    move-result-object p0

    invoke-virtual {p0}, Lfx/java/java17/Records$Point;->hashCode()I

    move-result p0

    return p0
.end method

.method public static pointSum(II)I
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "x",
            "y"
        }
    .end annotation

    .line 112
    new-instance v0, Lfx/java/java17/Records$Point;

    invoke-direct {v0, p0, p1}, Lfx/java/java17/Records$Point;-><init>(II)V

    .line 113
    invoke-virtual {v0}, Lfx/java/java17/Records$Point;->x()I

    move-result p0

    invoke-virtual {v0}, Lfx/java/java17/Records$Point;->y()I

    move-result p1

    add-int/2addr p0, p1

    return p0
.end method

.method public static pointText(II)Ljava/lang/String;
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "x",
            "y"
        }
    .end annotation

    .line 117
    new-instance v0, Lfx/java/java17/Records$Point;

    invoke-direct {v0, p0, p1}, Lfx/java/java17/Records$Point;-><init>(II)V

    invoke-virtual {v0}, Lfx/java/java17/Records$Point;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public static rangeContains(III)Z
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "lo",
            "hi",
            "v"
        }
    .end annotation

    .line 148
    new-instance v0, Lfx/java/java17/Records$Range;

    invoke-direct {v0, p0, p1}, Lfx/java/java17/Records$Range;-><init>(II)V

    invoke-virtual {v0, p2}, Lfx/java/java17/Records$Range;->contains(I)Z

    move-result p0

    return p0
.end method

.method public static rangeLength(II)I
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "lo",
            "hi"
        }
    .end annotation

    .line 144
    new-instance v0, Lfx/java/java17/Records$Range;

    invoke-direct {v0, p0, p1}, Lfx/java/java17/Records$Range;-><init>(II)V

    invoke-virtual {v0}, Lfx/java/java17/Records$Range;->length()I

    move-result p0

    return p0
.end method
