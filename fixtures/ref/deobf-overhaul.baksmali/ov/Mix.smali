.class public final Lov/Mix;
.super Ljava/lang/Object;
.source "Mix.java"


# direct methods
.method private constructor <init>()V
    .registers 1

    .line 5
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 6
    return-void
.end method

.method public static hashMod(I)I
    .registers 3
    .param p0, "x"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    .line 9
    const v0, -0x61c88647

    mul-int v0, v0, p0

    .line 10
    .local v0, "h":I
    rem-int/lit8 v1, v0, 0x64

    return v1
.end method

.method public static longLoop(JLjava/lang/String;)Ljava/lang/String;
    .registers 8
    .param p0, "n"    # J
    .param p2, "s"    # Ljava/lang/String;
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

    .line 61
    .local v0, "sb":Ljava/lang/StringBuilder;
    const-wide/16 v1, 0x0

    .local v1, "i":J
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

    .line 61
    const-wide/16 v3, 0x1

    add-long/2addr v1, v3

    goto :goto_0

    .line 64
    .end local v1    # "i":J
    :cond_0
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    return-object v1
.end method

.method public static longMix(J)J
    .registers 6
    .param p0, "x"    # J
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    .line 27
    const-wide v0, 0x5851f42d4c957f2dL    # 2.8296655102636685E117

    mul-long v0, v0, p0

    const-wide v2, 0x14057b7ef767814fL    # 3.190626645921225E-212

    add-long/2addr v0, v2

    const/16 v2, 0x21

    ushr-long/2addr v0, v2

    return-wide v0
.end method

.method public static negMin(I)I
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

    .line 23
    neg-int v0, p0

    return v0
.end method

.method public static overflowBranch(I)I
    .registers 3
    .param p0, "x"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    .line 14
    add-int/lit8 v0, p0, 0x1

    .line 15
    .local v0, "a":I
    if-gez v0, :cond_0

    const/4 v1, 0x1

    goto :goto_0

    :cond_0
    const/4 v1, 0x2

    :goto_0
    return v1
.end method

.method public static shiftMask(II)I
    .registers 3
    .param p0, "x"    # I
    .param p1, "n"    # I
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

    .line 19
    shl-int v0, p0, p1

    return v0
.end method

.method public static sparse(I)Ljava/lang/String;
    .registers 2
    .param p0, "k"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "k"
        }
    .end annotation

    .line 46
    sparse-switch p0, :sswitch_data_0

    .line 54
    const-string v0, "other"

    return-object v0

    .line 50
    :sswitch_0
    const-string v0, "five-k"

    return-object v0

    .line 48
    :sswitch_1
    const-string v0, "hundred"

    return-object v0

    .line 52
    :sswitch_2
    const-string v0, "minus-three"

    return-object v0

    nop

    :sswitch_data_0
    .sparse-switch
        -0x3 -> :sswitch_2
        0x64 -> :sswitch_1
        0x1388 -> :sswitch_0
    .end sparse-switch
.end method

.method public static sw(I)Ljava/lang/String;
    .registers 3
    .param p0, "k"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "k"
        }
    .end annotation

    .line 32
    const/16 v0, 0x7a

    sparse-switch p0, :sswitch_data_0

    .line 40
    const-string v0, "none"

    return-object v0

    .line 38
    :sswitch_0
    const-string v1, "\u0010\u001d"

    invoke-static {v1, v0}, Lov/Xor;->dec(Ljava/lang/String;I)Ljava/lang/String;

    move-result-object v0

    return-object v0

    .line 36
    :sswitch_1
    const-string v1, "\u0011\u001f\u0003"

    invoke-static {v1, v0}, Lov/Xor;->dec(Ljava/lang/String;I)Ljava/lang/String;

    move-result-object v0

    return-object v0

    .line 34
    :sswitch_2
    const-string v1, "\u001d\u001f\u000e"

    invoke-static {v1, v0}, Lov/Xor;->dec(Ljava/lang/String;I)Ljava/lang/String;

    move-result-object v0

    return-object v0

    nop

    :sswitch_data_0
    .sparse-switch
        0x1 -> :sswitch_2
        0x2 -> :sswitch_1
        0x7 -> :sswitch_0
    .end sparse-switch
.end method
