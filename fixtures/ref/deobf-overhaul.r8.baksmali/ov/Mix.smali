.class public final Lov/Mix;
.super Ljava/lang/Object;
.source "SourceFile"


# direct methods
.method private constructor <init>()V
    .registers 1

    .line 5
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static hashMod(I)I
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    const v0, -0x61c88647

    mul-int p0, p0, v0

    .line 10
    rem-int/lit8 p0, p0, 0x64

    return p0
.end method

.method public static longLoop(JLjava/lang/String;)Ljava/lang/String;
    .registers 8
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "n",
            "s"
        }
    .end annotation

    .line 60
    new-instance v0, Ljava/lang/StringBuilder;

    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    const-wide/16 v1, 0x0

    :goto_0
    cmp-long v3, v1, p0

    if-gez v3, :cond_0

    .line 62
    invoke-virtual {p2}, Ljava/lang/String;->length()I

    move-result v3

    int-to-long v3, v3

    rem-long v3, v1, v3

    long-to-int v4, v3

    invoke-virtual {p2, v4}, Ljava/lang/String;->charAt(I)C

    move-result v3

    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    const-wide/16 v3, 0x1

    add-long/2addr v1, v3

    goto :goto_0

    .line 64
    :cond_0
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public static longMix(J)J
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    const-wide v0, 0x5851f42d4c957f2dL    # 2.8296655102636685E117

    mul-long p0, p0, v0

    const-wide v0, 0x14057b7ef767814fL    # 3.190626645921225E-212

    add-long/2addr p0, v0

    const/16 v0, 0x21

    ushr-long/2addr p0, v0

    return-wide p0
.end method

.method public static negMin(I)I
    .registers 1
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    neg-int p0, p0

    return p0
.end method

.method public static overflowBranch(I)I
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    const/4 v0, 0x1

    add-int/2addr p0, v0

    if-gez p0, :cond_0

    return v0

    :cond_0
    const/4 p0, 0x2

    return p0
.end method

.method public static shiftMask(II)I
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "x",
            "n"
        }
    .end annotation

    shl-int/2addr p0, p1

    return p0
.end method

.method public static sparse(I)Ljava/lang/String;
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "k"
        }
    .end annotation

    const/4 v0, -0x3

    if-eq p0, v0, :cond_2

    const/16 v0, 0x64

    if-eq p0, v0, :cond_1

    const/16 v0, 0x1388

    if-eq p0, v0, :cond_0

    .line 54
    const-string p0, "other"

    return-object p0

    .line 50
    :cond_0
    const-string p0, "five-k"

    return-object p0

    .line 48
    :cond_1
    const-string p0, "hundred"

    return-object p0

    .line 52
    :cond_2
    const-string p0, "minus-three"

    return-object p0
.end method

.method public static sw(I)Ljava/lang/String;
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "k"
        }
    .end annotation

    const/4 v0, 0x1

    const/16 v1, 0x7a

    if-eq p0, v0, :cond_2

    const/4 v0, 0x2

    if-eq p0, v0, :cond_1

    const/4 v0, 0x7

    if-eq p0, v0, :cond_0

    .line 40
    const-string p0, "none"

    return-object p0

    .line 38
    :cond_0
    const-string p0, "\u0010\u001d"

    invoke-static {p0, v1}, Lov/Xor;->dec(Ljava/lang/String;I)Ljava/lang/String;

    move-result-object p0

    return-object p0

    .line 36
    :cond_1
    const-string p0, "\u0011\u001f\u0003"

    invoke-static {p0, v1}, Lov/Xor;->dec(Ljava/lang/String;I)Ljava/lang/String;

    move-result-object p0

    return-object p0

    .line 34
    :cond_2
    const-string p0, "\u001d\u001f\u000e"

    invoke-static {p0, v1}, Lov/Xor;->dec(Ljava/lang/String;I)Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method
