.class public Lsf/fixture/Use;
.super Ljava/lang/Object;
.source "SourceFile"


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 9
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static action()Ljava/lang/String;
    .registers 2

    const/16 v0, 0x1a

    .line 16
    new-array v0, v0, [B

    fill-array-data v0, :array_0

    const/16 v1, 0x8

    new-array v1, v1, [B

    fill-array-data v1, :array_1

    invoke-static {v0, v1}, Lcom/yausername/youtubedl_android/StringFog;->decrypt([B[B)Ljava/lang/String;

    move-result-object v0

    return-object v0

    nop

    :array_0
    .array-data 1
        -0x2ft
        0x6bt
        0x24t
        -0x48t
        0x4ft
        0xdt
        -0x57t
        -0x52t
        -0x27t
        0x6bt
        0x34t
        -0x51t
        0x4et
        0x10t
        -0x1dt
        -0x1ft
        -0x2dt
        0x71t
        0x29t
        -0x5bt
        0x4et
        0x4at
        -0x65t
        -0x37t
        -0xbt
        0x52t
    .end array-data

    nop

    :array_1
    .array-data 1
        -0x50t
        0x5t
        0x40t
        -0x36t
        0x20t
        0x64t
        -0x33t
        -0x80t
    .end array-data
.end method

.method public static param()Ljava/lang/String;
    .registers 2

    const/4 v0, 0x2

    .line 11
    new-array v0, v0, [B

    fill-array-data v0, :array_0

    const/16 v1, 0x8

    new-array v1, v1, [B

    fill-array-data v1, :array_1

    invoke-static {v0, v1}, Lcom/yausername/youtubedl_android/StringFog;->decrypt([B[B)Ljava/lang/String;

    move-result-object v0

    return-object v0

    :array_0
    .array-data 1
        -0x27t
        0x61t
    .end array-data

    nop

    :array_1
    .array-data 1
        -0x50t
        0x5t
        0x40t
        -0x36t
        0x20t
        0x64t
        -0x33t
        -0x80t
    .end array-data
.end method

.method public static secret()Ljava/lang/String;
    .registers 2

    const/16 v0, 0x16

    .line 24
    new-array v0, v0, [B

    fill-array-data v0, :array_0

    const/16 v1, 0x8

    new-array v1, v1, [B

    fill-array-data v1, :array_1

    invoke-static {v0, v1}, Lcom/yausername/youtubedl_android/StringFog;->decrypt([B[B)Ljava/lang/String;

    move-result-object v0

    return-object v0

    nop

    :array_0
    .array-data 1
        0x40t
        -0x68t
        0x60t
        -0x6at
        -0x49t
        0x7at
        0x4t
        -0x11t
        0x54t
        -0x34t
        0x61t
        -0x66t
        -0x46t
        0x6ft
        0x7t
        -0xct
        0x13t
        -0x66t
        0x73t
        -0x6dt
        -0x54t
        0x78t
    .end array-data

    nop

    :array_1
    .array-data 1
        0x33t
        -0x14t
        0x12t
        -0x1t
        -0x27t
        0x1dt
        0x62t
        -0x80t
    .end array-data
.end method

.method public static viaImpl()Ljava/lang/String;
    .registers 3

    .line 31
    new-instance v0, Lcom/github/megatronking/stringfog/xor/StringFogImpl;

    invoke-direct {v0}, Lcom/github/megatronking/stringfog/xor/StringFogImpl;-><init>()V

    const/4 v1, 0x2

    new-array v1, v1, [B

    fill-array-data v1, :array_0

    const/16 v2, 0x8

    new-array v2, v2, [B

    fill-array-data v2, :array_1

    invoke-virtual {v0, v1, v2}, Lcom/github/megatronking/stringfog/xor/StringFogImpl;->decrypt([B[B)Ljava/lang/String;

    move-result-object v0

    return-object v0

    nop

    :array_0
    .array-data 1
        -0x27t
        0x61t
    .end array-data

    nop

    :array_1
    .array-data 1
        -0x50t
        0x5t
        0x40t
        -0x36t
        0x20t
        0x64t
        -0x33t
        -0x80t
    .end array-data
.end method
