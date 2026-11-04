.class public Lfx/java/switches/Switches;
.super Ljava/lang/Object;
.source "Switches.java"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/java/switches/Switches$Color;
    }
.end annotation


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 4
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static defaultOnly(I)I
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

    .line 141
    nop

    .line 143
    mul-int/lit8 v0, p0, 0x2

    return v0
.end method

.method public static enumExpression(Lfx/java/switches/Switches$Color;)I
    .registers 2
    .param p0, "c"    # Lfx/java/switches/Switches$Color;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "c"
        }
    .end annotation

    .line 273
    invoke-virtual {p0}, Lfx/java/switches/Switches$Color;->ordinal()I

    move-result v0

    packed-switch v0, :pswitch_data_0

    new-instance v0, Ljava/lang/IncompatibleClassChangeError;

    invoke-direct {v0}, Ljava/lang/IncompatibleClassChangeError;-><init>()V

    throw v0

    .line 277
    :pswitch_0
    const/4 v0, 0x4

    goto :goto_0

    .line 276
    :pswitch_1
    const/4 v0, 0x3

    goto :goto_0

    .line 275
    :pswitch_2
    const/4 v0, 0x2

    goto :goto_0

    .line 274
    :pswitch_3
    const/4 v0, 0x1

    .line 273
    :goto_0
    return v0

    nop

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_3
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method public static expression(I)Ljava/lang/String;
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

    .line 261
    packed-switch p0, :pswitch_data_0

    .line 265
    const-string v0, "many"

    .line 266
    .local v0, "s":Ljava/lang/String;
    new-instance v1, Ljava/lang/StringBuilder;

    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    move-object v0, v1

    goto :goto_0

    .line 263
    .end local v0    # "s":Ljava/lang/String;
    :pswitch_0
    const-string v0, "few"

    goto :goto_0

    .line 262
    :pswitch_1
    const-string v0, "one"

    .line 261
    :goto_0
    return-object v0

    :pswitch_data_0
    .packed-switch 0x1
        :pswitch_1
        :pswitch_0
        :pswitch_0
    .end packed-switch
.end method

.method public static fallthrough(I)I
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

    .line 120
    const/4 v0, 0x0

    .line 121
    .local v0, "y":I
    packed-switch p0, :pswitch_data_0

    .line 134
    const/4 v0, -0x1

    goto :goto_0

    .line 128
    :pswitch_0
    add-int/lit8 v0, v0, 0x3

    .line 131
    :pswitch_1
    add-int/lit8 v0, v0, 0x2d

    .line 132
    goto :goto_0

    .line 123
    :pswitch_2
    add-int/lit8 v0, v0, 0x1

    .line 125
    :pswitch_3
    add-int/lit8 v0, v0, 0x2

    .line 126
    nop

    .line 136
    :goto_0
    return v0

    nop

    :pswitch_data_0
    .packed-switch 0x1
        :pswitch_2
        :pswitch_3
        :pswitch_0
        :pswitch_1
        :pswitch_1
    .end packed-switch
.end method

.method public static inLoop([I)I
    .registers 5
    .param p0, "xs"    # [I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "xs"
        }
    .end annotation

    .line 240
    const/4 v0, 0x0

    .line 241
    .local v0, "acc":I
    array-length v1, p0

    const/4 v2, 0x0

    :goto_0
    if-ge v2, v1, :cond_0

    aget v3, p0, v2

    .line 242
    .local v3, "x":I
    packed-switch v3, :pswitch_data_0

    .line 252
    add-int/lit8 v0, v0, -0x1

    goto :goto_1

    .line 249
    :pswitch_0
    add-int/lit8 v0, v0, 0x2

    .line 250
    goto :goto_1

    .line 246
    :pswitch_1
    add-int/lit8 v0, v0, 0x1

    .line 247
    goto :goto_1

    .line 244
    :pswitch_2
    goto :goto_2

    .line 254
    :goto_1
    mul-int/lit8 v0, v0, 0x2

    .line 241
    .end local v3    # "x":I
    :goto_2
    add-int/lit8 v2, v2, 0x1

    goto :goto_0

    .line 256
    :cond_0
    return v0

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method public static nested(II)I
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

    .line 216
    packed-switch p0, :pswitch_data_0

    .line 234
    const/4 v0, 0x0

    return v0

    .line 227
    :pswitch_0
    packed-switch p1, :pswitch_data_1

    .line 231
    const/4 v0, 0x5

    return v0

    .line 229
    :pswitch_1
    const/4 v0, 0x4

    return v0

    .line 218
    :pswitch_2
    packed-switch p1, :pswitch_data_2

    .line 224
    const/4 v0, 0x3

    return v0

    .line 222
    :pswitch_3
    const/4 v0, 0x2

    return v0

    .line 220
    :pswitch_4
    const/4 v0, 0x1

    return v0

    nop

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_2
        :pswitch_0
    .end packed-switch

    :pswitch_data_1
    .packed-switch 0x0
        :pswitch_1
    .end packed-switch

    :pswitch_data_2
    .packed-switch 0x0
        :pswitch_4
        :pswitch_3
    .end packed-switch
.end method

.method public static onChar(C)I
    .registers 2
    .param p0, "c"    # C
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "c"
        }
    .end annotation

    .line 172
    sparse-switch p0, :sswitch_data_0

    .line 184
    const/4 v0, 0x0

    return v0

    .line 178
    :sswitch_0
    const/4 v0, 0x1

    return v0

    .line 180
    :sswitch_1
    const/4 v0, 0x2

    return v0

    .line 182
    :sswitch_2
    const/4 v0, 0x3

    return v0

    nop

    :sswitch_data_0
    .sparse-switch
        0xa -> :sswitch_2
        0x20 -> :sswitch_1
        0x61 -> :sswitch_0
        0x65 -> :sswitch_0
        0x69 -> :sswitch_0
        0x6f -> :sswitch_0
        0x75 -> :sswitch_0
    .end sparse-switch
.end method

.method public static onEnum(Lfx/java/switches/Switches$Color;)I
    .registers 2
    .param p0, "c"    # Lfx/java/switches/Switches$Color;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "c"
        }
    .end annotation

    .line 106
    invoke-virtual {p0}, Lfx/java/switches/Switches$Color;->ordinal()I

    move-result v0

    packed-switch v0, :pswitch_data_0

    .line 114
    const/4 v0, 0x0

    return v0

    .line 112
    :pswitch_0
    const/16 v0, 0xff

    return v0

    .line 110
    :pswitch_1
    const v0, 0xff00

    return v0

    .line 108
    :pswitch_2
    const/high16 v0, 0xff0000

    return v0

    nop

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method public static onNarrow(BS)I
    .registers 3
    .param p0, "b"    # B
    .param p1, "s"    # S
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "b",
            "s"
        }
    .end annotation

    .line 191
    packed-switch p0, :pswitch_data_0

    .line 199
    :pswitch_0
    const/4 v0, 0x0

    .local v0, "r":I
    goto :goto_0

    .line 196
    .end local v0    # "r":I
    :pswitch_1
    const/4 v0, 0x2

    .line 197
    .restart local v0    # "r":I
    goto :goto_0

    .line 193
    .end local v0    # "r":I
    :pswitch_2
    const/4 v0, 0x1

    .line 194
    .restart local v0    # "r":I
    nop

    .line 201
    :goto_0
    sparse-switch p1, :sswitch_data_0

    .line 209
    add-int/lit8 v0, v0, 0x1e

    goto :goto_1

    .line 206
    :sswitch_0
    add-int/lit8 v0, v0, 0x14

    .line 207
    goto :goto_1

    .line 203
    :sswitch_1
    add-int/lit8 v0, v0, 0xa

    .line 204
    nop

    .line 211
    :goto_1
    return v0

    :pswitch_data_0
    .packed-switch -0x1
        :pswitch_2
        :pswitch_0
        :pswitch_1
    .end packed-switch

    :sswitch_data_0
    .sparse-switch
        0x100 -> :sswitch_1
        0x200 -> :sswitch_0
    .end sparse-switch
.end method

.method public static onString(Ljava/lang/String;)I
    .registers 9
    .param p0, "s"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "s"
        }
    .end annotation

    .line 86
    invoke-virtual {p0}, Ljava/lang/String;->hashCode()I

    move-result v0

    const/4 v1, 0x5

    const/4 v2, 0x4

    const/4 v3, 0x3

    const/4 v4, 0x2

    const/4 v5, 0x1

    const/4 v6, 0x0

    const/4 v7, -0x1

    sparse-switch v0, :sswitch_data_0

    :cond_0
    goto :goto_0

    :sswitch_0
    const-string v0, "three"

    invoke-virtual {p0, v0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_0

    move v0, v1

    goto :goto_1

    :sswitch_1
    const-string v0, "two"

    invoke-virtual {p0, v0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_0

    move v0, v4

    goto :goto_1

    :sswitch_2
    const-string v0, "one"

    invoke-virtual {p0, v0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_0

    move v0, v5

    goto :goto_1

    :sswitch_3
    const-string v0, "BB"

    invoke-virtual {p0, v0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_1

    move v0, v2

    goto :goto_1

    :cond_1
    const-string v0, "Aa"

    invoke-virtual {p0, v0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_0

    move v0, v3

    goto :goto_1

    :sswitch_4
    const-string v0, ""

    invoke-virtual {p0, v0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_0

    move v0, v6

    goto :goto_1

    :goto_0
    move v0, v7

    :goto_1
    packed-switch v0, :pswitch_data_0

    .line 100
    return v7

    .line 98
    :pswitch_0
    return v1

    .line 96
    :pswitch_1
    return v2

    .line 94
    :pswitch_2
    return v3

    .line 92
    :pswitch_3
    return v4

    .line 90
    :pswitch_4
    return v5

    .line 88
    :pswitch_5
    return v6

    :sswitch_data_0
    .sparse-switch
        0x0 -> :sswitch_4
        0x840 -> :sswitch_3
        0x1ae66 -> :sswitch_2
        0x1c24c -> :sswitch_1
        0x693a59e -> :sswitch_0
    .end sparse-switch

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_5
        :pswitch_4
        :pswitch_3
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method public static packed(I)I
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

    .line 12
    packed-switch p0, :pswitch_data_0

    .line 24
    const/4 v0, -0x1

    return v0

    .line 22
    :pswitch_0
    const/16 v0, 0xe

    return v0

    .line 20
    :pswitch_1
    const/16 v0, 0xd

    return v0

    .line 18
    :pswitch_2
    const/16 v0, 0xc

    return v0

    .line 16
    :pswitch_3
    const/16 v0, 0xb

    return v0

    .line 14
    :pswitch_4
    const/16 v0, 0xa

    return v0

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_4
        :pswitch_3
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method public static packedNegative(I)I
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

    .line 30
    packed-switch p0, :pswitch_data_0

    .line 44
    const/4 v0, 0x0

    return v0

    .line 42
    :pswitch_0
    const/4 v0, 0x6

    return v0

    .line 40
    :pswitch_1
    const/4 v0, 0x5

    return v0

    .line 38
    :pswitch_2
    const/4 v0, 0x4

    return v0

    .line 36
    :pswitch_3
    const/4 v0, 0x3

    return v0

    .line 34
    :pswitch_4
    const/4 v0, 0x2

    return v0

    .line 32
    :pswitch_5
    const/4 v0, 0x1

    return v0

    nop

    :pswitch_data_0
    .packed-switch -0x3
        :pswitch_5
        :pswitch_4
        :pswitch_3
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method public static packedWithHoles(I)I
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

    .line 70
    packed-switch p0, :pswitch_data_0

    .line 80
    :pswitch_0
    const/4 v0, 0x0

    return v0

    .line 78
    :pswitch_1
    const/4 v0, 0x4

    return v0

    .line 76
    :pswitch_2
    const/4 v0, 0x3

    return v0

    .line 74
    :pswitch_3
    const/4 v0, 0x2

    return v0

    .line 72
    :pswitch_4
    const/4 v0, 0x1

    return v0

    nop

    :pswitch_data_0
    .packed-switch 0xa
        :pswitch_4
        :pswitch_0
        :pswitch_3
        :pswitch_2
        :pswitch_0
        :pswitch_0
        :pswitch_1
    .end packed-switch
.end method

.method public static shared(II)I
    .registers 4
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

    .line 284
    packed-switch p0, :pswitch_data_0

    .line 295
    move v0, p1

    .local v0, "r":I
    goto :goto_0

    .line 292
    .end local v0    # "r":I
    :pswitch_0
    add-int/lit8 v0, p1, -0x3

    .line 293
    .restart local v0    # "r":I
    goto :goto_0

    .line 289
    .end local v0    # "r":I
    :pswitch_1
    mul-int/lit8 v0, p1, 0x2

    .line 290
    .restart local v0    # "r":I
    goto :goto_0

    .line 286
    .end local v0    # "r":I
    :pswitch_2
    add-int/lit8 v0, p1, 0x1

    .line 287
    .restart local v0    # "r":I
    nop

    .line 298
    :goto_0
    mul-int v1, v0, v0

    return v1

    nop

    :pswitch_data_0
    .packed-switch 0x1
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method public static singleCase(I)I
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

    .line 149
    packed-switch p0, :pswitch_data_0

    .line 153
    const/4 v0, 0x0

    return v0

    .line 151
    :pswitch_0
    const/4 v0, 0x1

    return v0

    nop

    :pswitch_data_0
    .packed-switch 0x7
        :pswitch_0
    .end packed-switch
.end method

.method public static sparse(I)I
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

    .line 50
    sparse-switch p0, :sswitch_data_0

    .line 64
    const/4 v0, 0x0

    return v0

    .line 62
    :sswitch_0
    const/4 v0, 0x6

    return v0

    .line 60
    :sswitch_1
    const/4 v0, 0x5

    return v0

    .line 58
    :sswitch_2
    const/4 v0, 0x4

    return v0

    .line 56
    :sswitch_3
    const/4 v0, 0x3

    return v0

    .line 54
    :sswitch_4
    const/4 v0, 0x2

    return v0

    .line 52
    :sswitch_5
    const/4 v0, 0x1

    return v0

    nop

    :sswitch_data_0
    .sparse-switch
        -0x3e8 -> :sswitch_5
        0x1 -> :sswitch_4
        0x64 -> :sswitch_3
        0x3e8 -> :sswitch_2
        0x186a0 -> :sswitch_1
        0x7fffffff -> :sswitch_0
    .end sparse-switch
.end method

.method public static twoCases(I)I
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

    .line 158
    const/4 v0, 0x0

    .line 159
    .local v0, "r":I
    sparse-switch p0, :sswitch_data_0

    goto :goto_0

    .line 164
    :sswitch_0
    const/16 v0, 0x1388

    goto :goto_0

    .line 161
    :sswitch_1
    const/16 v0, 0x32

    .line 162
    nop

    .line 167
    :goto_0
    return v0

    :sswitch_data_0
    .sparse-switch
        0x5 -> :sswitch_1
        0x1f4 -> :sswitch_0
    .end sparse-switch
.end method
