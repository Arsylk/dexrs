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

    .line 13
    return-void
.end method

.method public static bagEquals(I)Z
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

    .line 163
    add-int/lit8 v0, p0, 0x1

    add-int/lit8 v1, p0, 0x2

    filled-new-array {p0, v0, v1}, [I

    move-result-object v0

    .line 164
    .local v0, "items":[I
    new-instance v1, Lfx/java/java17/Records$Bag;

    invoke-direct {v1, v0}, Lfx/java/java17/Records$Bag;-><init>([I)V

    .line 165
    .local v1, "same":Lfx/java/java17/Records$Bag;
    new-instance v2, Lfx/java/java17/Records$Bag;

    invoke-direct {v2, v0}, Lfx/java/java17/Records$Bag;-><init>([I)V

    invoke-virtual {v1, v2}, Lfx/java/java17/Records$Bag;->equals(Ljava/lang/Object;)Z

    move-result v2

    if-eqz v2, :cond_0

    new-instance v2, Lfx/java/java17/Records$Bag;

    invoke-virtual {v0}, [I->clone()Ljava/lang/Object;

    move-result-object v3

    check-cast v3, [I

    invoke-direct {v2, v3}, Lfx/java/java17/Records$Bag;-><init>([I)V

    invoke-virtual {v1, v2}, Lfx/java/java17/Records$Bag;->equals(Ljava/lang/Object;)Z

    move-result v2

    if-nez v2, :cond_0

    .line 166
    invoke-virtual {v1}, Lfx/java/java17/Records$Bag;->total()I

    move-result v2

    mul-int/lit8 v3, p0, 0x3

    add-int/lit8 v3, v3, 0x3

    if-ne v2, v3, :cond_0

    const/4 v2, 0x1

    goto :goto_0

    :cond_0
    const/4 v2, 0x0

    .line 165
    :goto_0
    return v2
.end method

.method public static emptyRecord()Z
    .registers 3

    .line 170
    new-instance v0, Lfx/java/java17/Records$Empty;

    invoke-direct {v0}, Lfx/java/java17/Records$Empty;-><init>()V

    .line 171
    .local v0, "e":Lfx/java/java17/Records$Empty;
    invoke-virtual {v0}, Lfx/java/java17/Records$Empty;->isEmpty()Z

    move-result v1

    if-eqz v1, :cond_0

    new-instance v1, Lfx/java/java17/Records$Empty;

    invoke-direct {v1}, Lfx/java/java17/Records$Empty;-><init>()V

    invoke-virtual {v0, v1}, Lfx/java/java17/Records$Empty;->equals(Ljava/lang/Object;)Z

    move-result v1

    if-eqz v1, :cond_0

    invoke-virtual {v0}, Lfx/java/java17/Records$Empty;->toString()Ljava/lang/String;

    move-result-object v1

    const-string v2, "Empty[]"

    invoke-virtual {v1, v2}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z

    move-result v1

    if-eqz v1, :cond_0

    const/4 v1, 0x1

    goto :goto_0

    :cond_0
    const/4 v1, 0x0

    :goto_0
    return v1
.end method

.method public static localRecord(II)Ljava/lang/String;
    .registers 6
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

    .line 181
    new-instance v0, Lfx/java/java17/Records$1MinMax;

    if-ge p0, p1, :cond_0

    invoke-direct {v0, p0, p1}, Lfx/java/java17/Records$1MinMax;-><init>(II)V

    goto :goto_0

    :cond_0
    invoke-direct {v0, p1, p0}, Lfx/java/java17/Records$1MinMax;-><init>(II)V

    .line 182
    .local v0, "m":Lfx/java/java17/Records$1MinMax;
    :goto_0
    invoke-static {v0}, Ljava/lang/String;->valueOf(Ljava/lang/Object;)Ljava/lang/String;

    move-result-object v1

    invoke-virtual {v0}, Lfx/java/java17/Records$1MinMax;->spread()I

    move-result v2

    new-instance v3, Ljava/lang/StringBuilder;

    invoke-direct {v3}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v3, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    const-string v3, "="

    invoke-virtual {v1, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    return-object v1
.end method

.method public static mixedEquals(ID)Z
    .registers 20
    .param p0, "i"    # I
    .param p1, "d"    # D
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

    .line 134
    move/from16 v5, p0

    move-wide/from16 v9, p1

    new-instance v0, Lfx/java/java17/Records$Mixed;

    const/4 v13, 0x0

    if-lez v5, :cond_0

    const/4 v1, 0x1

    goto :goto_0

    :cond_0
    move v1, v13

    :goto_0
    int-to-byte v2, v5

    int-to-short v3, v5

    int-to-char v4, v5

    int-to-long v6, v5

    const-wide/16 v14, 0x3

    mul-long/2addr v6, v14

    double-to-float v8, v9

    new-instance v11, Ljava/lang/StringBuilder;

    invoke-direct {v11}, Ljava/lang/StringBuilder;-><init>()V

    const-string v12, "s"

    invoke-virtual {v11, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v11

    invoke-virtual {v11, v5}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v11

    invoke-virtual {v11}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v11

    invoke-direct/range {v0 .. v11}, Lfx/java/java17/Records$Mixed;-><init>(ZBSCIJFDLjava/lang/String;)V

    .line 135
    .local v0, "a":Lfx/java/java17/Records$Mixed;
    move-object v1, v0

    .end local v0    # "a":Lfx/java/java17/Records$Mixed;
    .local v1, "a":Lfx/java/java17/Records$Mixed;
    new-instance v0, Lfx/java/java17/Records$Mixed;

    move-object v2, v1

    if-lez v5, :cond_1

    const/4 v1, 0x1

    goto :goto_1

    :cond_1
    move v1, v13

    .end local v1    # "a":Lfx/java/java17/Records$Mixed;
    .local v2, "a":Lfx/java/java17/Records$Mixed;
    :goto_1
    move-object v3, v2

    .end local v2    # "a":Lfx/java/java17/Records$Mixed;
    .local v3, "a":Lfx/java/java17/Records$Mixed;
    int-to-byte v2, v5

    move-object v4, v3

    .end local v3    # "a":Lfx/java/java17/Records$Mixed;
    .local v4, "a":Lfx/java/java17/Records$Mixed;
    int-to-short v3, v5

    move-object v6, v4

    .end local v4    # "a":Lfx/java/java17/Records$Mixed;
    .local v6, "a":Lfx/java/java17/Records$Mixed;
    int-to-char v4, v5

    int-to-long v7, v5

    mul-long/2addr v7, v14

    move-object v11, v6

    move-wide v6, v7

    .end local v6    # "a":Lfx/java/java17/Records$Mixed;
    .local v11, "a":Lfx/java/java17/Records$Mixed;
    double-to-float v8, v9

    new-instance v14, Ljava/lang/StringBuilder;

    invoke-direct {v14}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v14, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v12

    invoke-virtual {v12, v5}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v12

    invoke-virtual {v12}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v12

    move-object/from16 v16, v12

    move-object v12, v11

    move-object/from16 v11, v16

    .end local v11    # "a":Lfx/java/java17/Records$Mixed;
    .local v12, "a":Lfx/java/java17/Records$Mixed;
    invoke-direct/range {v0 .. v11}, Lfx/java/java17/Records$Mixed;-><init>(ZBSCIJFDLjava/lang/String;)V

    .line 136
    .local v0, "b":Lfx/java/java17/Records$Mixed;
    invoke-virtual {v12, v0}, Lfx/java/java17/Records$Mixed;->equals(Ljava/lang/Object;)Z

    move-result v1

    if-eqz v1, :cond_2

    invoke-virtual {v12}, Lfx/java/java17/Records$Mixed;->hashCode()I

    move-result v1

    invoke-virtual {v0}, Lfx/java/java17/Records$Mixed;->hashCode()I

    move-result v2

    if-ne v1, v2, :cond_2

    const/4 v13, 0x1

    :cond_2
    return v13
.end method

.method public static mixedText(I)Ljava/lang/String;
    .registers 13
    .param p0, "i"    # I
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

    .end local p0    # "i":I
    .local v5, "i":I
    invoke-direct/range {v0 .. v11}, Lfx/java/java17/Records$Mixed;-><init>(ZBSCIJFDLjava/lang/String;)V

    invoke-virtual {v0}, Lfx/java/java17/Records$Mixed;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public static nameText(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;
    .registers 7
    .param p0, "first"    # Ljava/lang/String;
    .param p1, "last"    # Ljava/lang/String;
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
    .local v0, "n":Lfx/java/java17/Records$Name;
    invoke-virtual {v0}, Lfx/java/java17/Records$Name;->first()Ljava/lang/String;

    move-result-object v1

    invoke-virtual {v0}, Lfx/java/java17/Records$Name;->last()Ljava/lang/String;

    move-result-object v2

    invoke-static {v0}, Ljava/lang/String;->valueOf(Ljava/lang/Object;)Ljava/lang/String;

    move-result-object v3

    new-instance v4, Ljava/lang/StringBuilder;

    invoke-direct {v4}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v4, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    const-string v4, "/"

    invoke-virtual {v1, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    return-object v1
.end method

.method public static pairSwap(Ljava/lang/String;I)Ljava/lang/String;
    .registers 8
    .param p0, "a"    # Ljava/lang/String;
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

    .line 157
    new-instance v0, Lfx/java/java17/Records$Pair;

    invoke-static {p1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v1

    invoke-direct {v0, p0, v1}, Lfx/java/java17/Records$Pair;-><init>(Ljava/lang/Object;Ljava/lang/Object;)V

    .line 158
    .local v0, "p":Lfx/java/java17/Records$Pair;, "Lfx/java/java17/Records$Pair<Ljava/lang/String;Ljava/lang/Integer;>;"
    invoke-virtual {v0}, Lfx/java/java17/Records$Pair;->swap()Lfx/java/java17/Records$Pair;

    move-result-object v1

    .line 159
    .local v1, "q":Lfx/java/java17/Records$Pair;, "Lfx/java/java17/Records$Pair<Ljava/lang/Integer;Ljava/lang/String;>;"
    invoke-virtual {v1}, Lfx/java/java17/Records$Pair;->first()Ljava/lang/Object;

    move-result-object v2

    invoke-static {v2}, Ljava/lang/String;->valueOf(Ljava/lang/Object;)Ljava/lang/String;

    move-result-object v2

    invoke-virtual {v1}, Lfx/java/java17/Records$Pair;->second()Ljava/lang/Object;

    move-result-object v3

    check-cast v3, Ljava/lang/String;

    invoke-static {v1}, Ljava/lang/String;->valueOf(Ljava/lang/Object;)Ljava/lang/String;

    move-result-object v4

    new-instance v5, Ljava/lang/StringBuilder;

    invoke-direct {v5}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v5, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v2

    const-string v5, ":"

    invoke-virtual {v2, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v2

    return-object v2
.end method

.method public static pointChain(I)I
    .registers 5
    .param p0, "x"    # I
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

    sget-object v1, Lfx/java/java17/Records$Point;->ORIGIN:Lfx/java/java17/Records$Point;

    invoke-virtual {v0, v1}, Lfx/java/java17/Records$Point;->plus(Lfx/java/java17/Records$Point;)Lfx/java/java17/Records$Point;

    move-result-object v0

    new-instance v1, Lfx/java/java17/Records$Point;

    const/4 v2, 0x1

    const/4 v3, 0x2

    invoke-direct {v1, v2, v3}, Lfx/java/java17/Records$Point;-><init>(II)V

    invoke-virtual {v0, v1}, Lfx/java/java17/Records$Point;->plus(Lfx/java/java17/Records$Point;)Lfx/java/java17/Records$Point;

    move-result-object v0

    invoke-virtual {v0}, Lfx/java/java17/Records$Point;->manhattan()I

    move-result v0

    return v0
.end method

.method public static pointEquals(IIII)Z
    .registers 6
    .param p0, "x"    # I
    .param p1, "y"    # I
    .param p2, "u"    # I
    .param p3, "v"    # I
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

    new-instance v1, Lfx/java/java17/Records$Point;

    invoke-direct {v1, p2, p3}, Lfx/java/java17/Records$Point;-><init>(II)V

    invoke-virtual {v0, v1}, Lfx/java/java17/Records$Point;->equals(Ljava/lang/Object;)Z

    move-result v0

    return v0
.end method

.method public static pointHash(II)I
    .registers 3
    .param p0, "x"    # I
    .param p1, "y"    # I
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

    move-result-object v0

    invoke-virtual {v0}, Lfx/java/java17/Records$Point;->hashCode()I

    move-result v0

    return v0
.end method

.method public static pointSum(II)I
    .registers 5
    .param p0, "x"    # I
    .param p1, "y"    # I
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
    .local v0, "p":Lfx/java/java17/Records$Point;
    invoke-virtual {v0}, Lfx/java/java17/Records$Point;->x()I

    move-result v1

    invoke-virtual {v0}, Lfx/java/java17/Records$Point;->y()I

    move-result v2

    add-int/2addr v1, v2

    return v1
.end method

.method public static pointText(II)Ljava/lang/String;
    .registers 3
    .param p0, "x"    # I
    .param p1, "y"    # I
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

    move-result-object v0

    return-object v0
.end method

.method public static rangeContains(III)Z
    .registers 4
    .param p0, "lo"    # I
    .param p1, "hi"    # I
    .param p2, "v"    # I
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

    move-result v0

    return v0
.end method

.method public static rangeLength(II)I
    .registers 3
    .param p0, "lo"    # I
    .param p1, "hi"    # I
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

    move-result v0

    return v0
.end method
