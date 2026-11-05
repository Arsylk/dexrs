.class public Lfx/java/debuginfo/DebugInfo;
.super Ljava/lang/Object;
.source "SourceFile"


# instance fields
.field private field:I


# direct methods
.method public static synthetic $r8$lambda$Bp_e0ObmmvKSiYfyiDU3OX-Ix-Y(I)V
    .registers 1

    invoke-static {p0}, Lfx/java/debuginfo/DebugInfo;->lambda$lambda$0(I)V

    return-void
.end method

.method public constructor <init>()V
    .registers 1

    .line 8
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static earlyEnd(I)I
    .registers 1
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "p"
        }
    .end annotation

    shl-int/lit8 p0, p0, 0x1

    add-int/lit8 p0, p0, 0x1

    mul-int/lit8 p0, p0, 0x3

    add-int/lit8 p0, p0, -0x1

    return p0
.end method

.method public static empty()V
    .registers 0

    return-void
.end method

.method public static genericLocal(Ljava/util/List;)I
    .registers 2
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
    new-instance v0, Ljava/util/ArrayList;

    invoke-direct {v0}, Ljava/util/ArrayList;-><init>()V

    .line 163
    invoke-virtual {v0, p0}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    .line 165
    invoke-virtual {v0}, Ljava/util/ArrayList;->size()I

    move-result p0

    return p0
.end method

.method public static lambda(I)Ljava/lang/Runnable;
    .registers 2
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

.method private static synthetic lambda$lambda$0(I)V
    .registers 2

    .line 174
    sget-object v0, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v0, p0}, Ljava/io/PrintStream;->println(I)V

    return-void
.end method

.method public static lateStart(I)I
    .registers 1
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "p"
        }
    .end annotation

    if-lez p0, :cond_0

    return p0

    :cond_0
    neg-int p0, p0

    return p0
.end method

.method public static lines(I[I)I
    .registers 5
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

    add-int/lit8 v0, p0, 0x3

    const/4 v1, 0x3

    if-gt v0, v1, :cond_0

    add-int/lit8 p0, p0, 0x6

    .line 92
    :cond_0
    array-length v0, p1

    const/4 v1, 0x0

    :goto_0
    if-ge v1, v0, :cond_1

    aget v2, p1, v1

    add-int/2addr p0, v2

    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    :cond_1
    const/4 v0, 0x1

    if-eq p0, v0, :cond_2

    const/16 p0, 0x14

    goto :goto_1

    :cond_2
    const/16 p0, 0xa

    .line 103
    :goto_1
    :try_start_0
    array-length p1, p1

    div-int/2addr p0, p1
    :try_end_0
    .catch Ljava/lang/ArithmeticException; {:try_start_0 .. :try_end_0} :catch_0

    return p0

    :catch_0
    const/4 p0, -0x1

    return p0
.end method

.method public static loops(I)I
    .registers 8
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
    if-ge v1, p0, :cond_0

    add-int/2addr v2, v1

    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    :cond_0
    int-to-long v3, p0

    :goto_1
    const-wide/16 v5, 0x0

    cmp-long v1, v3, v5

    if-lez v1, :cond_1

    long-to-int v1, v3

    add-int/2addr v2, v1

    const-wide/16 v5, 0x1

    sub-long/2addr v3, v5

    goto :goto_1

    :cond_1
    :goto_2
    if-ge v0, p0, :cond_2

    shl-int/lit8 v1, v0, 0x1

    add-int/2addr v2, v1

    add-int/lit8 v0, v0, 0x1

    goto :goto_2

    :cond_2
    return v2
.end method

.method public static manyLocals(I)J
    .registers 15
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "seed"
        }
    .end annotation

    add-int/lit8 v0, p0, 0x1

    add-int/lit8 v1, p0, 0x3

    add-int/lit8 p0, p0, 0x6

    int-to-long v2, p0

    const-wide/16 v4, 0x4

    add-long/2addr v4, v2

    const-wide/16 v6, 0x9

    add-long/2addr v2, v6

    long-to-float v6, v2

    const/high16 v7, 0x40c00000    # 6.0f

    add-float/2addr v6, v7

    float-to-double v7, v6

    const-wide/high16 v9, 0x401c000000000000L    # 7.0

    add-double/2addr v7, v9

    .line 69
    new-instance v9, Ljava/lang/StringBuilder;

    const-string v10, "h"

    invoke-direct {v9, v10}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v9, v7, v8}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    invoke-virtual {v9}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v9

    .line 72
    new-instance v10, Ljava/util/ArrayList;

    invoke-direct {v10}, Ljava/util/ArrayList;-><init>()V

    .line 73
    invoke-virtual {v10, v9}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    const/4 v11, 0x0

    .line 76
    invoke-virtual {v9, v11}, Ljava/lang/String;->charAt(I)C

    move-result v11

    int-to-short v12, v11

    int-to-byte v13, v12

    add-int/2addr v0, v1

    add-int/2addr v0, p0

    int-to-long v0, v0

    add-long/2addr v0, v4

    add-long/2addr v0, v2

    float-to-long v2, v6

    add-long/2addr v0, v2

    double-to-long v2, v7

    add-long/2addr v0, v2

    .line 79
    invoke-virtual {v9}, Ljava/lang/Object;->hashCode()I

    move-result p0

    int-to-long v2, p0

    add-long/2addr v0, v2

    const-wide/16 v2, 0x3

    add-long/2addr v0, v2

    invoke-virtual {v10}, Ljava/util/ArrayList;->size()I

    move-result p0

    int-to-long v2, p0

    add-long/2addr v0, v2

    const/4 p0, 0x1

    int-to-long v2, p0

    add-long/2addr v0, v2

    int-to-long v2, v11

    add-long/2addr v0, v2

    int-to-long v2, v12

    add-long/2addr v0, v2

    int-to-long v2, v13

    add-long/2addr v0, v2

    return-wide v0
.end method

.method public static params(BSCZIJFDLjava/lang/Object;[ILjava/util/List;)Ljava/lang/String;
    .registers 14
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
    invoke-static {p10}, Ljava/lang/String;->valueOf(Ljava/lang/Object;)Ljava/lang/String;

    move-result-object p10

    array-length p11, p11

    invoke-interface {p12}, Ljava/util/List;->size()I

    move-result p12

    new-instance v0, Ljava/lang/StringBuilder;

    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v0, p1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v0, p2}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    invoke-virtual {v0, p3}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;

    invoke-virtual {v0, p4}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v0, p5, p6}, Ljava/lang/StringBuilder;->append(J)Ljava/lang/StringBuilder;

    invoke-virtual {v0, p7}, Ljava/lang/StringBuilder;->append(F)Ljava/lang/StringBuilder;

    invoke-virtual {v0, p8, p9}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    invoke-virtual {v0, p10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v0, p11}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v0, p12}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public static reuse(I)I
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    add-int/lit8 p0, p0, 0x1

    .line 50
    new-instance v0, Ljava/lang/StringBuilder;

    const-string v1, "s"

    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    .line 51
    invoke-virtual {p0}, Ljava/lang/String;->length()I

    move-result p0

    int-to-long v0, p0

    long-to-int p0, v0

    return p0
.end method


# virtual methods
.method public compute(IJLjava/lang/String;)I
    .registers 7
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

    add-int/lit8 p1, p1, 0x1

    shl-int/lit8 p0, p1, 0x1

    add-int/2addr p1, p0

    .line 26
    new-instance p0, Ljava/lang/StringBuilder;

    invoke-direct {p0}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {p0, p4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {p0, p1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {p0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    .line 27
    invoke-virtual {p0}, Ljava/lang/String;->length()I

    move-result p0

    add-int/2addr p0, p1

    const/4 p1, 0x0

    :goto_0
    if-ge p1, p0, :cond_0

    int-to-long v0, p1

    mul-long/2addr v0, v0

    add-long/2addr p2, v0

    add-int/lit8 p1, p1, 0x1

    goto :goto_0

    :cond_0
    const-wide/16 p0, 0xa

    cmp-long p0, p2, p0

    if-lez p0, :cond_1

    long-to-double p0, p2

    const-wide/high16 p2, 0x4000000000000000L    # 2.0

    div-double/2addr p0, p2

    double-to-int p0, p0

    return p0

    :cond_1
    long-to-float p0, p2

    const/high16 p1, 0x40800000    # 4.0f

    div-float/2addr p0, p1

    float-to-int p0, p0

    return p0
.end method

.method public instance(I)V
    .registers 3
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

    add-int/2addr p1, v0

    .line 113
    iput p1, p0, Lfx/java/debuginfo/DebugInfo;->field:I

    return-void
.end method
