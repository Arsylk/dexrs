.class public Lfx/java/debuginfo/DebugInfo;
.super Ljava/lang/Object;
.source "DebugInfo.java"


# instance fields
.field private field:I


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 8
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static earlyEnd(I)I
    .registers 3
    .param p0, "p"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "p"
        }
    .end annotation

    .line 132
    mul-int/lit8 v0, p0, 0x2

    .line 133
    .local v0, "tmp":I
    add-int/lit8 v0, v0, 0x1

    .line 136
    .local v0, "result":I
    mul-int/lit8 v1, v0, 0x3

    .line 137
    .local v1, "tmp2":I
    add-int/lit8 v1, v1, -0x1

    .line 139
    .end local v0    # "result":I
    .local v1, "result":I
    return v1
.end method

.method public static empty()V
    .registers 0

    .line 170
    return-void
.end method

.method public static genericLocal(Ljava/util/List;)I
    .registers 5
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "in"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Ljava/util/List<",
            "Ljava/lang/String;",
            ">;)I"
        }
    .end annotation

    .line 162
    .local p0, "in":Ljava/util/List;, "Ljava/util/List<Ljava/lang/String;>;"
    new-instance v0, Ljava/util/ArrayList;

    invoke-direct {v0}, Ljava/util/ArrayList;-><init>()V

    .line 163
    .local v0, "nested":Ljava/util/List;, "Ljava/util/List<Ljava/util/List<Ljava/lang/String;>;>;"
    invoke-interface {v0, p0}, Ljava/util/List;->add(Ljava/lang/Object;)Z

    .line 164
    const/4 v1, 0x0

    .line 165
    .local v1, "table":Ljava/util/Map;, "Ljava/util/Map<Ljava/lang/String;Ljava/util/List<Ljava/lang/Integer;>;>;"
    invoke-interface {v0}, Ljava/util/List;->size()I

    move-result v2

    if-nez v1, :cond_0

    const/4 v3, 0x0

    goto :goto_0

    :cond_0
    invoke-interface {v1}, Ljava/util/Map;->size()I

    move-result v3

    :goto_0
    add-int/2addr v2, v3

    return v2
.end method

.method public static lambda(I)Ljava/lang/Runnable;
    .registers 2
    .param p0, "captured"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "captured"
        }
    .end annotation

    .line 174
    new-instance v0, Lfx/java/debuginfo/DebugInfo$0;

    invoke-direct {v0, p0}, Lfx/java/debuginfo/DebugInfo$0;-><init>(I)V

    return-object v0
.end method

.method static synthetic lambda$lambda$0(I)V
    .registers 2
    .param p0, "captured"    # I

    .line 174
    sget-object v0, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v0, p0}, Ljava/io/PrintStream;->println(I)V

    return-void
.end method

.method public static lateStart(I)I
    .registers 2
    .param p0, "p"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "p"
        }
    .end annotation

    .line 120
    if-lez p0, :cond_0

    .line 121
    move v0, p0

    .local v0, "late":I
    goto :goto_0

    .line 123
    .end local v0    # "late":I
    :cond_0
    neg-int v0, p0

    .line 125
    .restart local v0    # "late":I
    :goto_0
    return v0
.end method

.method public static lines(I[I)I
    .registers 6
    .param p0, "x"    # I
    .param p1, "xs"    # [I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "x",
            "xs"
        }
    .end annotation

    .line 84
    add-int/lit8 v0, p0, 0x1

    add-int/lit8 v0, v0, 0x2

    .line 87
    .local v0, "y":I
    const/4 v1, 0x3

    if-le v0, v1, :cond_0

    .line 88
    add-int/lit8 v0, v0, -0x3

    goto :goto_0

    .line 90
    :cond_0
    add-int/2addr v0, v1

    .line 92
    :goto_0
    array-length v1, p1

    const/4 v2, 0x0

    :goto_1
    if-ge v2, v1, :cond_1

    aget v3, p1, v2

    .line 93
    .local v3, "v":I
    add-int/2addr v0, v3

    .line 92
    .end local v3    # "v":I
    add-int/lit8 v2, v2, 0x1

    goto :goto_1

    .line 95
    :cond_1
    packed-switch v0, :pswitch_data_0

    .line 100
    const/16 v0, 0x14

    goto :goto_2

    .line 97
    :pswitch_0
    const/16 v0, 0xa

    .line 98
    nop

    .line 103
    :goto_2
    :try_start_0
    array-length v1, p1

    div-int v1, v0, v1
    :try_end_0
    .catch Ljava/lang/ArithmeticException; {:try_start_0 .. :try_end_0} :catch_0

    .line 106
    .end local v0    # "y":I
    .local v1, "y":I
    goto :goto_3

    .line 104
    .end local v1    # "y":I
    .restart local v0    # "y":I
    :catch_0
    move-exception v1

    .line 105
    .local v1, "e":Ljava/lang/ArithmeticException;
    const/4 v0, -0x1

    move v1, v0

    .line 107
    .end local v0    # "y":I
    .local v1, "y":I
    :goto_3
    return v1

    :pswitch_data_0
    .packed-switch 0x1
        :pswitch_0
    .end packed-switch
.end method

.method public static loops(I)I
    .registers 6
    .param p0, "n"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    .line 144
    const/4 v0, 0x0

    .line 145
    .local v0, "acc":I
    const/4 v1, 0x0

    .local v1, "i":I
    :goto_0
    if-ge v1, p0, :cond_0

    .line 146
    add-int/2addr v0, v1

    .line 145
    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    .line 148
    .end local v1    # "i":I
    :cond_0
    int-to-long v1, p0

    .local v1, "j":J
    :goto_1
    const-wide/16 v3, 0x0

    cmp-long v3, v1, v3

    if-lez v3, :cond_1

    .line 149
    long-to-int v3, v1

    add-int/2addr v0, v3

    .line 148
    const-wide/16 v3, 0x1

    sub-long/2addr v1, v3

    goto :goto_1

    .line 151
    .end local v1    # "j":J
    :cond_1
    const/4 v1, 0x0

    .line 152
    .local v1, "k":I
    :goto_2
    if-ge v1, p0, :cond_2

    .line 153
    mul-int/lit8 v2, v1, 0x2

    .line 154
    .local v2, "step":I
    add-int/2addr v0, v2

    .line 155
    nop

    .end local v2    # "step":I
    add-int/lit8 v1, v1, 0x1

    .line 156
    goto :goto_2

    .line 157
    :cond_2
    return v0
.end method

.method public static manyLocals(I)J
    .registers 27
    .param p0, "seed"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "seed"
        }
    .end annotation

    .line 62
    add-int/lit8 v0, p0, 0x1

    .line 63
    .local v0, "a":I
    add-int/lit8 v1, v0, 0x2

    .line 64
    .local v1, "b":I
    add-int/lit8 v2, v1, 0x3

    .line 65
    .local v2, "c":I
    int-to-long v3, v2

    const-wide/16 v5, 0x4

    add-long/2addr v3, v5

    .line 66
    .local v3, "d":J
    const-wide/16 v5, 0x5

    add-long/2addr v5, v3

    .line 67
    .local v5, "e":J
    long-to-float v7, v5

    const/high16 v8, 0x40c00000    # 6.0f

    add-float/2addr v7, v8

    .line 68
    .local v7, "f":F
    float-to-double v8, v7

    const-wide/high16 v10, 0x401c000000000000L    # 7.0

    add-double/2addr v8, v10

    .line 69
    .local v8, "g":D
    new-instance v10, Ljava/lang/StringBuilder;

    invoke-direct {v10}, Ljava/lang/StringBuilder;-><init>()V

    const-string v11, "h"

    invoke-virtual {v10, v11}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v10

    invoke-virtual {v10, v8, v9}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    move-result-object v10

    invoke-virtual {v10}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v10

    .line 70
    .local v10, "h":Ljava/lang/String;
    move-object v11, v10

    .line 71
    .local v11, "k":Ljava/lang/Object;
    filled-new-array {v0, v1, v2}, [I

    move-result-object v12

    .line 72
    .local v12, "m":[I
    new-instance v13, Ljava/util/ArrayList;

    invoke-direct {v13}, Ljava/util/ArrayList;-><init>()V

    .line 73
    .local v13, "n":Ljava/util/List;, "Ljava/util/List<Ljava/lang/String;>;"
    invoke-interface {v13, v10}, Ljava/util/List;->add(Ljava/lang/Object;)Z

    .line 74
    const/4 v14, 0x0

    .line 75
    .local v14, "p":Ljava/util/Map;, "Ljava/util/Map<Ljava/lang/String;Ljava/lang/Integer;>;"
    const/4 v15, 0x0

    const/16 v16, 0x1

    if-nez v14, :cond_0

    move/from16 v17, v16

    goto :goto_0

    :cond_0
    move/from16 v17, v15

    .line 76
    .local v17, "q":Z
    :goto_0
    move/from16 v18, v0

    .end local v0    # "a":I
    .local v18, "a":I
    invoke-virtual {v10, v15}, Ljava/lang/String;->charAt(I)C

    move-result v0

    .line 77
    .local v0, "r":C
    int-to-short v15, v0

    .line 78
    .local v15, "t":S
    move/from16 v19, v1

    .end local v1    # "b":I
    .local v19, "b":I
    int-to-byte v1, v15

    .line 79
    .local v1, "u":B
    add-int v20, v18, v19

    move/from16 v21, v2

    .end local v2    # "c":I
    .local v21, "c":I
    add-int v2, v20, v21

    move-wide/from16 v22, v3

    .end local v3    # "d":J
    .local v22, "d":J
    int-to-long v2, v2

    add-long v2, v2, v22

    add-long/2addr v2, v5

    move-wide/from16 v24, v2

    float-to-long v2, v7

    add-long v2, v24, v2

    move-wide/from16 v24, v2

    double-to-long v2, v8

    add-long v2, v24, v2

    invoke-virtual {v11}, Ljava/lang/Object;->hashCode()I

    move-result v4

    move-wide/from16 v24, v2

    int-to-long v2, v4

    add-long v2, v24, v2

    array-length v4, v12

    move-wide/from16 v24, v2

    int-to-long v2, v4

    add-long v2, v24, v2

    invoke-interface {v13}, Ljava/util/List;->size()I

    move-result v4

    move-wide/from16 v24, v2

    int-to-long v2, v4

    add-long v2, v24, v2

    if-eqz v17, :cond_1

    move/from16 v4, v16

    goto :goto_1

    :cond_1
    const/4 v4, 0x0

    :goto_1
    move-wide/from16 v24, v2

    int-to-long v2, v4

    add-long v2, v24, v2

    move-wide/from16 v24, v2

    int-to-long v2, v0

    add-long v2, v24, v2

    move-wide/from16 v24, v2

    int-to-long v2, v15

    add-long v2, v24, v2

    move-wide/from16 v24, v2

    int-to-long v2, v1

    add-long v2, v24, v2

    return-wide v2
.end method

.method public static params(BSCZIJFDLjava/lang/Object;[ILjava/util/List;)Ljava/lang/String;
    .registers 25
    .param p0, "b"    # B
    .param p1, "s"    # S
    .param p2, "c"    # C
    .param p3, "z"    # Z
    .param p4, "i"    # I
    .param p5, "l"    # J
    .param p7, "f"    # F
    .param p8, "d"    # D
    .param p10, "o"    # Ljava/lang/Object;
    .param p11, "arr"    # [I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "b",
            "s",
            "c",
            "z",
            "i",
            "l",
            "f",
            "d",
            "o",
            "arr",
            "generic"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(BSCZIJFD",
            "Ljava/lang/Object;",
            "[I",
            "Ljava/util/List<",
            "Ljava/lang/String;",
            ">;)",
            "Ljava/lang/String;"
        }
    .end annotation

    .line 15
    .local p12, "generic":Ljava/util/List;, "Ljava/util/List<Ljava/lang/String;>;"
    invoke-static/range {p10 .. p10}, Ljava/lang/String;->valueOf(Ljava/lang/Object;)Ljava/lang/String;

    move-result-object v0

    move-object/from16 v1, p11

    array-length v2, v1

    invoke-interface/range {p12 .. p12}, Ljava/util/List;->size()I

    move-result v3

    new-instance v4, Ljava/lang/StringBuilder;

    invoke-direct {v4}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v4, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v4

    invoke-virtual {v4, p1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v4

    invoke-virtual {v4, p2}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    move-result-object v4

    move v5, p3

    invoke-virtual {v4, p3}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;

    move-result-object v4

    move/from16 v6, p4

    invoke-virtual {v4, v6}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v4

    move-wide/from16 v7, p5

    invoke-virtual {v4, v7, v8}, Ljava/lang/StringBuilder;->append(J)Ljava/lang/StringBuilder;

    move-result-object v4

    move/from16 v9, p7

    invoke-virtual {v4, v9}, Ljava/lang/StringBuilder;->append(F)Ljava/lang/StringBuilder;

    move-result-object v4

    move-wide/from16 v10, p8

    invoke-virtual {v4, v10, v11}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    move-result-object v4

    invoke-virtual {v4, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static reuse(I)I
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

    .line 46
    move v0, p0

    .line 47
    .local v0, "x":I
    add-int/lit8 v0, v0, 0x1

    .line 50
    .end local p0    # "n":I
    .local v0, "n":I
    new-instance p0, Ljava/lang/StringBuilder;

    invoke-direct {p0}, Ljava/lang/StringBuilder;-><init>()V

    const-string v1, "s"

    invoke-virtual {p0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object p0

    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object p0

    invoke-virtual {p0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    .line 51
    .local p0, "x":Ljava/lang/String;
    invoke-virtual {p0}, Ljava/lang/String;->length()I

    move-result p0

    .line 54
    .end local v0    # "n":I
    .local p0, "n":I
    int-to-long v0, p0

    .line 55
    .local v0, "x":J
    long-to-int p0, v0

    .line 57
    .end local v0    # "x":J
    return p0
.end method


# virtual methods
.method public compute(IJLjava/lang/String;)I
    .registers 13
    .param p1, "first"    # I
    .param p2, "second"    # J
    .param p4, "third"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "first",
            "second",
            "third"
        }
    .end annotation

    .line 20
    add-int/lit8 v0, p1, 0x1

    .line 22
    .local v0, "a":I
    mul-int/lit8 v1, v0, 0x2

    .line 23
    .local v1, "inner":I
    add-int/2addr v0, v1

    .line 26
    .end local v1    # "inner":I
    new-instance v1, Ljava/lang/StringBuilder;

    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v1, p4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    .line 27
    .local v1, "inner":Ljava/lang/String;
    invoke-virtual {v1}, Ljava/lang/String;->length()I

    move-result v2

    add-int/2addr v0, v2

    .line 29
    .end local v1    # "inner":Ljava/lang/String;
    move-wide v1, p2

    .line 30
    .local v1, "acc":J
    const/4 v3, 0x0

    .local v3, "i":I
    :goto_0
    if-ge v3, v0, :cond_0

    .line 31
    int-to-long v4, v3

    int-to-long v6, v3

    mul-long/2addr v4, v6

    .line 32
    .local v4, "sq":J
    add-long/2addr v1, v4

    .line 30
    .end local v4    # "sq":J
    add-int/lit8 v3, v3, 0x1

    goto :goto_0

    .line 34
    .end local v3    # "i":I
    :cond_0
    const-wide/16 v3, 0xa

    cmp-long v3, v1, v3

    if-lez v3, :cond_1

    .line 35
    long-to-double v3, v1

    const-wide/high16 v5, 0x4000000000000000L    # 2.0

    div-double/2addr v3, v5

    .line 36
    .local v3, "half":D
    double-to-int v5, v3

    return v5

    .line 38
    .end local v3    # "half":D
    :cond_1
    long-to-float v3, v1

    const/high16 v4, 0x40800000    # 4.0f

    div-float/2addr v3, v4

    .line 39
    .local v3, "quarter":F
    float-to-int v4, v3

    return v4
.end method

.method public instance(I)V
    .registers 4
    .param p1, "p"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "p"
        }
    .end annotation

    .line 112
    iget v0, p0, Lfx/java/debuginfo/DebugInfo;->field:I

    .line 113
    .local v0, "before":I
    add-int v1, p1, v0

    iput v1, p0, Lfx/java/debuginfo/DebugInfo;->field:I

    .line 114
    return-void
.end method
