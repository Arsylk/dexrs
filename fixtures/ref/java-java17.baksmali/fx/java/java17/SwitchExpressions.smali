.class public final Lfx/java/java17/SwitchExpressions;
.super Ljava/lang/Object;
.source "SwitchExpressions.java"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/java/java17/SwitchExpressions$Level;
    }
.end annotation


# direct methods
.method private constructor <init>()V
    .registers 1

    .line 10
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 11
    return-void
.end method

.method public static arrowBlock(I)Ljava/lang/String;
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

    .line 39
    packed-switch p0, :pswitch_data_0

    .line 47
    if-gez p0, :cond_0

    .line 48
    const-string v0, "negative"

    goto :goto_0

    .line 43
    :pswitch_0
    const-string v0, "medium"

    .line 44
    .local v0, "base":Ljava/lang/String;
    const/4 v1, 0x5

    if-ne p0, v1, :cond_1

    sget-object v1, Ljava/util/Locale;->ROOT:Ljava/util/Locale;

    invoke-virtual {v0, v1}, Ljava/lang/String;->toUpperCase(Ljava/util/Locale;)Ljava/lang/String;

    move-result-object v1

    move-object v0, v1

    goto :goto_0

    .line 41
    .end local v0    # "base":Ljava/lang/String;
    :pswitch_1
    const-string v0, "small"

    goto :goto_0

    .line 40
    :pswitch_2
    const-string v0, "zero"

    goto :goto_0

    .line 50
    :cond_0
    const-string v0, "large"

    .line 52
    :cond_1
    :goto_0
    nop

    .line 53
    .local v0, "s":Ljava/lang/String;
    invoke-virtual {v0}, Ljava/lang/String;->length()I

    move-result v1

    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v2

    const-string v3, "/"

    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    return-object v1

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_2
        :pswitch_1
        :pswitch_1
        :pswitch_1
        :pswitch_0
        :pswitch_0
        :pswitch_0
    .end packed-switch
.end method

.method public static asArgument(I)J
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

    .line 120
    rem-int/lit8 v0, p0, 0x3

    packed-switch v0, :pswitch_data_0

    .line 123
    const-wide/16 v0, -0x3

    goto :goto_0

    .line 122
    :pswitch_0
    const-wide/16 v0, 0x1e

    goto :goto_0

    .line 121
    :pswitch_1
    const-wide/16 v0, 0x3

    .line 124
    :goto_0
    nop

    .line 120
    const-wide/16 v2, 0x5

    invoke-static {v0, v1, v2, v3}, Ljava/lang/Math;->max(JJ)J

    move-result-wide v0

    packed-switch p0, :pswitch_data_1

    .line 126
    const-wide/16 v2, 0x0

    goto :goto_1

    .line 125
    :pswitch_2
    const-wide/16 v2, 0x1

    .line 127
    :goto_1
    add-long/2addr v0, v2

    .line 120
    return-wide v0

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_1
        :pswitch_0
    .end packed-switch

    :pswitch_data_1
    .packed-switch 0x7
        :pswitch_2
    .end packed-switch
.end method

.method public static booleanResult(I)Z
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

    .line 168
    and-int/lit8 v0, p0, 0x1

    const/4 v1, 0x0

    const/4 v2, 0x1

    packed-switch v0, :pswitch_data_0

    .line 170
    move v0, v1

    goto :goto_0

    .line 169
    :pswitch_0
    move v0, v2

    .line 171
    :goto_0
    nop

    .line 172
    .local v0, "even":Z
    if-gez p0, :cond_0

    move v1, v2

    :cond_0
    xor-int/2addr v1, v0

    return v1

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_0
    .end packed-switch
.end method

.method public static charYield(C)I
    .registers 4
    .param p0, "c"    # C
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "c"
        }
    .end annotation

    .line 71
    sparse-switch p0, :sswitch_data_0

    .line 75
    new-instance v0, Ljava/lang/IllegalArgumentException;

    new-instance v1, Ljava/lang/StringBuilder;

    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    const-string v2, "not a vowel: "

    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    invoke-direct {v0, v1}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    throw v0

    .line 73
    :sswitch_0
    const/4 v0, 0x2

    goto :goto_0

    .line 72
    :sswitch_1
    const/4 v0, 0x1

    goto :goto_0

    .line 74
    :sswitch_2
    const/4 v0, 0x0

    .line 71
    :goto_0
    return v0

    :sswitch_data_0
    .sparse-switch
        0xa -> :sswitch_2
        0x20 -> :sswitch_2
        0x61 -> :sswitch_1
        0x65 -> :sswitch_1
        0x69 -> :sswitch_1
        0x6f -> :sswitch_1
        0x75 -> :sswitch_1
        0x79 -> :sswitch_0
    .end sparse-switch
.end method

.method public static enumByName(Ljava/lang/String;)I
    .registers 2
    .param p0, "name"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "name"
        }
    .end annotation

    .line 92
    invoke-static {p0}, Lfx/java/java17/SwitchExpressions$Level;->valueOf(Ljava/lang/String;)Lfx/java/java17/SwitchExpressions$Level;

    move-result-object v0

    invoke-static {v0}, Lfx/java/java17/SwitchExpressions;->enumYield(Lfx/java/java17/SwitchExpressions$Level;)I

    move-result v0

    return v0
.end method

.method public static enumYield(Lfx/java/java17/SwitchExpressions$Level;)I
    .registers 3
    .param p0, "level"    # Lfx/java/java17/SwitchExpressions$Level;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "level"
        }
    .end annotation

    .line 81
    invoke-virtual {p0}, Lfx/java/java17/SwitchExpressions$Level;->ordinal()I

    move-result v0

    packed-switch v0, :pswitch_data_0

    new-instance v0, Ljava/lang/IncompatibleClassChangeError;

    invoke-direct {v0}, Ljava/lang/IncompatibleClassChangeError;-><init>()V

    throw v0

    .line 87
    :pswitch_0
    const/16 v0, 0x64

    goto :goto_0

    .line 84
    :pswitch_1
    const/16 v0, 0xa

    .line 85
    .local v0, "base":I
    mul-int/lit8 v1, v0, 0x2

    move v0, v1

    goto :goto_0

    .line 82
    .end local v0    # "base":I
    :pswitch_2
    const/4 v0, 0x1

    .line 81
    :goto_0
    return v0

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method public static loopArm(II)I
    .registers 5
    .param p0, "kind"    # I
    .param p1, "n"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "kind",
            "n"
        }
    .end annotation

    .line 132
    packed-switch p0, :pswitch_data_0

    .line 147
    move v0, p1

    goto :goto_2

    .line 141
    :pswitch_0
    and-int/lit8 v0, p1, 0x7

    .line 142
    .local v0, "k":I
    :goto_0
    if-lez v0, :cond_0

    rem-int/lit8 v1, v0, 0x5

    if-eqz v1, :cond_0

    .line 143
    add-int/lit8 v0, v0, -0x1

    goto :goto_0

    .line 145
    :cond_0
    goto :goto_2

    .line 134
    .end local v0    # "k":I
    :pswitch_1
    const/4 v0, 0x0

    .line 135
    .local v0, "sum":I
    const/4 v1, 0x0

    .local v1, "i":I
    :goto_1
    and-int/lit8 v2, p1, 0xf

    if-ge v1, v2, :cond_1

    .line 136
    add-int/2addr v0, v1

    .line 135
    add-int/lit8 v1, v1, 0x1

    goto :goto_1

    .line 138
    .end local v1    # "i":I
    :cond_1
    nop

    .line 132
    .end local v0    # "sum":I
    :goto_2
    return v0

    nop

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method public static nested(II)I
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

    .line 97
    packed-switch p0, :pswitch_data_0

    .line 114
    const/4 v1, -0x1

    goto :goto_1

    .line 104
    :pswitch_0
    and-int/lit8 v0, p1, 0x3

    packed-switch v0, :pswitch_data_1

    .line 110
    const/16 v0, 0xc

    goto :goto_0

    .line 108
    :pswitch_1
    const/16 v0, 0xb

    goto :goto_0

    .line 106
    :pswitch_2
    const/16 v0, 0xa

    .line 111
    :goto_0
    nop

    .line 112
    .local v0, "inner":I
    add-int v1, v0, p0

    goto :goto_1

    .line 98
    .end local v0    # "inner":I
    :pswitch_3
    packed-switch p1, :pswitch_data_2

    .line 101
    const/4 v1, 0x2

    goto :goto_1

    .line 100
    :pswitch_4
    const/4 v1, 0x1

    goto :goto_1

    .line 99
    :pswitch_5
    const/4 v1, 0x0

    .line 97
    :goto_1
    return v1

    nop

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_3
        :pswitch_0
    .end packed-switch

    :pswitch_data_1
    .packed-switch 0x0
        :pswitch_2
        :pswitch_1
    .end packed-switch

    :pswitch_data_2
    .packed-switch 0x0
        :pswitch_5
        :pswitch_4
    .end packed-switch
.end method

.method public static stringYield(Ljava/lang/String;)I
    .registers 5
    .param p0, "s"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "s"
        }
    .end annotation

    .line 58
    invoke-virtual {p0}, Ljava/lang/String;->hashCode()I

    move-result v0

    const/4 v1, 0x2

    const/4 v2, 0x1

    const/4 v3, -0x1

    sparse-switch v0, :sswitch_data_0

    :cond_0
    goto :goto_0

    :sswitch_0
    const-string v0, "two"

    invoke-virtual {p0, v0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_0

    move v0, v2

    goto :goto_1

    :sswitch_1
    const-string v0, "one"

    invoke-virtual {p0, v0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_0

    const/4 v0, 0x0

    goto :goto_1

    :sswitch_2
    const-string v0, "BB"

    invoke-virtual {p0, v0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_1

    const/4 v0, 0x3

    goto :goto_1

    :cond_1
    const-string v0, "Aa"

    invoke-virtual {p0, v0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_0

    move v0, v1

    goto :goto_1

    :goto_0
    move v0, v3

    :goto_1
    packed-switch v0, :pswitch_data_0

    .line 65
    invoke-virtual {p0}, Ljava/lang/String;->length()I

    move-result v0

    mul-int/lit8 v1, v0, -0x1

    goto :goto_2

    .line 62
    :pswitch_0
    invoke-virtual {p0}, Ljava/lang/String;->hashCode()I

    move-result v1

    .line 63
    .local v1, "h":I
    goto :goto_2

    .line 60
    .end local v1    # "h":I
    :pswitch_1
    goto :goto_2

    .line 59
    :pswitch_2
    move v1, v2

    .line 58
    :goto_2
    return v1

    :sswitch_data_0
    .sparse-switch
        0x840 -> :sswitch_2
        0x1ae66 -> :sswitch_1
        0x1c24c -> :sswitch_0
    .end sparse-switch

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_2
        :pswitch_1
        :pswitch_0
        :pswitch_0
    .end packed-switch
.end method

.method public static tryArm(ILjava/lang/String;)I
    .registers 5
    .param p0, "kind"    # I
    .param p1, "s"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "kind",
            "s"
        }
    .end annotation

    .line 153
    packed-switch p0, :pswitch_data_0

    .line 162
    new-instance v0, Ljava/lang/IllegalStateException;

    new-instance v1, Ljava/lang/StringBuilder;

    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    const-string v2, "kind "

    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    invoke-direct {v0, v1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    throw v0

    .line 161
    :pswitch_0
    if-nez p1, :cond_0

    const/4 v0, 0x0

    goto :goto_0

    :cond_0
    invoke-virtual {p1}, Ljava/lang/String;->length()I

    move-result v0

    goto :goto_0

    .line 156
    :pswitch_1
    :try_start_0
    invoke-static {p1}, Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I

    move-result v0
    :try_end_0
    .catch Ljava/lang/NumberFormatException; {:try_start_0 .. :try_end_0} :catch_0

    goto :goto_0

    .line 157
    :catch_0
    move-exception v0

    .line 158
    .local v0, "e":Ljava/lang/NumberFormatException;
    const/4 v1, -0x1

    move v0, v1

    .line 153
    .end local v0    # "e":Ljava/lang/NumberFormatException;
    :goto_0
    return v0

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method public static yieldColon(I)I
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

    .line 19
    packed-switch p0, :pswitch_data_0

    .line 33
    neg-int v0, p0

    goto :goto_0

    .line 28
    :pswitch_0
    const/4 v0, 0x3

    if-le p0, v0, :cond_0

    .line 29
    const/16 v0, 0x28

    goto :goto_0

    .line 31
    :cond_0
    const/16 v0, -0x28

    goto :goto_0

    .line 24
    :pswitch_1
    mul-int/lit8 v0, p0, 0x7

    .line 25
    .local v0, "t":I
    add-int/lit8 v1, v0, 0x1

    move v0, v1

    goto :goto_0

    .line 21
    .end local v0    # "t":I
    :pswitch_2
    const/16 v0, 0xa

    .line 19
    :goto_0
    return v0

    nop

    :pswitch_data_0
    .packed-switch 0x1
        :pswitch_2
        :pswitch_1
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method
