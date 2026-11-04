.class public Lfx/smali/payloads/Payloads;
.super Ljava/lang/Object;
.source "Payloads.smali"


# direct methods
.method public static fills()V
    .registers 8

    const/4 v0, 0x3

    new-array v1, v0, [B

    fill-array-data v1, :array_0

    const/4 v0, 0x5

    new-array v2, v0, [Z

    fill-array-data v2, :array_1

    const/4 v0, 0x3

    new-array v3, v0, [S

    fill-array-data v3, :array_2

    new-array v4, v0, [C

    fill-array-data v4, :array_3

    new-array v5, v0, [I

    fill-array-data v5, :array_4

    new-array v6, v0, [F

    fill-array-data v6, :array_5

    new-array v7, v0, [J

    fill-array-data v7, :array_6

    new-array v7, v0, [D

    fill-array-data v7, :array_7

    const/4 v0, 0x1

    new-array v1, v0, [B

    fill-array-data v1, :array_8

    const/4 v0, 0x0

    new-array v1, v0, [B

    fill-array-data v1, :array_9

    return-void

    :array_0
    .array-data 1
        0x1t
        -0x2t
        0x7ft
    .end array-data

    :array_1
    .array-data 1
        0x1t
        0x0t
        0x1t
        0x1t
        0x0t
    .end array-data

    nop

    :array_2
    .array-data 2
        0x1s
        -0x2s
        0x7fffs
    .end array-data

    nop

    :array_3
    .array-data 2
        0x61s
        0x1234s
        -0x1s
    .end array-data

    nop

    :array_4
    .array-data 4
        0x1
        -0x2
        0x7fffffff
    .end array-data

    :array_5
    .array-data 4
        0x3fc00000    # 1.5f
        -0x3ff00000    # -2.25f
        0x7fc00000    # Float.NaN
    .end array-data

    :array_6
    .array-data 8
        0x1
        -0x2
        0x7fffffffffffffffL
    .end array-data

    :array_7
    .array-data 8
        0x3ff8000000000000L    # 1.5
        -0x3ffe000000000000L    # -2.25
        0x7ff8000000000000L    # Double.NaN
    .end array-data

    :array_8
    .array-data 1
        0x2at
    .end array-data

    nop

    :array_9
    .array-data 4
    .end array-data
.end method

.method public static interleaved(I)I
    .registers 3

    const/4 v0, 0x2

    new-array v1, v0, [I

    fill-array-data v1, :array_0

    goto :goto_0

    nop

    :array_0
    .array-data 4
        0xa
        0xb
    .end array-data

    :goto_0
    packed-switch p0, :pswitch_data_0

    goto :goto_1

    :pswitch_data_0
    .packed-switch 0x1
        :pswitch_0
        :pswitch_1
    .end packed-switch

    :goto_1
    const/4 v0, 0x0

    return v0

    :pswitch_0
    sparse-switch p0, :sswitch_data_0

    :pswitch_1
    :sswitch_0
    const/4 v0, 0x1

    return v0

    nop

    :sswitch_data_0
    .sparse-switch
        0x1 -> :sswitch_0
    .end sparse-switch

    const/4 v0, 0x2

    return v0
.end method

.method public static packedNegative(I)I
    .registers 2

    packed-switch p0, :pswitch_data_0

    const/4 v0, 0x0

    return v0

    :pswitch_0
    const/4 v0, 0x1

    return v0

    :pswitch_1
    const/4 v0, 0x2

    return v0

    :pswitch_2
    const/4 v0, 0x3

    return v0

    :pswitch_3
    const/4 v0, 0x4

    return v0

    nop

    :pswitch_data_0
    .packed-switch -0x3
        :pswitch_0
        :pswitch_1
        :pswitch_2
        :pswitch_2
        :pswitch_3
    .end packed-switch
.end method

.method public static packedSingle(I)I
    .registers 2

    packed-switch p0, :pswitch_data_0

    const/4 v0, 0x0

    return v0

    :pswitch_0
    const/4 v0, 0x1

    return v0

    nop

    :pswitch_data_0
    .packed-switch 0x7fffffff
        :pswitch_0
    .end packed-switch
.end method

.method public static sparseEmpty(I)I
    .registers 2

    sparse-switch p0, :sswitch_data_0

    const/4 v0, 0x0

    return v0

    nop

    :sswitch_data_0
    .sparse-switch
    .end sparse-switch
.end method

.method public static sparseMixed(I)I
    .registers 2

    sparse-switch p0, :sswitch_data_0

    const/4 v0, 0x0

    return v0

    :sswitch_0
    const/4 v0, 0x1

    return v0

    :sswitch_1
    const/4 v0, 0x2

    return v0

    :sswitch_2
    const/4 v0, 0x3

    return v0

    :sswitch_3
    const/4 v0, 0x4

    return v0

    :sswitch_4
    const/4 v0, 0x5

    return v0

    nop

    :sswitch_data_0
    .sparse-switch
        -0x80000000 -> :sswitch_0
        -0x64 -> :sswitch_1
        0x0 -> :sswitch_2
        0x5 -> :sswitch_2
        0x3e8 -> :sswitch_3
        0x7fffffff -> :sswitch_4
    .end sparse-switch
.end method

.method public static wideTable()[J
    .registers 2

    const/16 v0, 0x41

    new-array v1, v0, [J

    fill-array-data v1, :array_0

    return-object v1

    :array_0
    .array-data 8
        0x0
        0x1
        0x2
        0x3
        0x4
        0x5
        0x6
        0x7
        0x8
        0x9
        0xa
        0xb
        0xc
        0xd
        0xe
        0xf
        0x10
        0x11
        0x12
        0x13
        0x14
        0x15
        0x16
        0x17
        0x18
        0x19
        0x1a
        0x1b
        0x1c
        0x1d
        0x1e
        0x1f
        0x20
        0x21
        0x22
        0x23
        0x24
        0x25
        0x26
        0x27
        0x28
        0x29
        0x2a
        0x2b
        0x2c
        0x2d
        0x2e
        0x2f
        0x30
        0x31
        0x32
        0x33
        0x34
        0x35
        0x36
        0x37
        0x38
        0x39
        0x3a
        0x3b
        0x3c
        0x3d
        0x3e
        0x3f
        0x40
    .end array-data
.end method
