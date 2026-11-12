.class public final Lcom/github/megatronking/stringfog/xor/StringFogImpl;
.super Ljava/lang/Object;
.source "StringFogImpl.java"

# interfaces
.implements Lcom/github/megatronking/stringfog/IStringFog;


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 6
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method private static xor([B[B)[B
    .registers 8
    .param p0, "bArr"    # [B
    .param p1, "bArr2"    # [B
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "bArr",
            "bArr2"
        }
    .end annotation

    .line 23
    array-length v0, p0

    .line 24
    .local v0, "length":I
    array-length v1, p1

    .line 25
    .local v1, "length2":I
    const/4 v2, 0x0

    .line 26
    .local v2, "i":I
    const/4 v3, 0x0

    .line 27
    .local v3, "i2":I
    :goto_0
    if-ge v2, v0, :cond_1

    .line 28
    if-lt v3, v1, :cond_0

    .line 29
    const/4 v3, 0x0

    .line 31
    :cond_0
    aget-byte v4, p0, v2

    aget-byte v5, p1, v3

    xor-int/2addr v4, v5

    int-to-byte v4, v4

    aput-byte v4, p0, v2

    .line 32
    add-int/lit8 v2, v2, 0x1

    .line 33
    add-int/lit8 v3, v3, 0x1

    goto :goto_0

    .line 35
    :cond_1
    return-object p0
.end method


# virtual methods
.method public decrypt([B[B)Ljava/lang/String;
    .registers 6
    .param p1, "bArr"    # [B
    .param p2, "bArr2"    # [B
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "bArr",
            "bArr2"
        }
    .end annotation

    .line 19
    new-instance v0, Ljava/lang/String;

    invoke-static {p1, p2}, Lcom/github/megatronking/stringfog/xor/StringFogImpl;->xor([B[B)[B

    move-result-object v1

    sget-object v2, Ljava/nio/charset/StandardCharsets;->UTF_8:Ljava/nio/charset/Charset;

    invoke-direct {v0, v1, v2}, Ljava/lang/String;-><init>([BLjava/nio/charset/Charset;)V

    return-object v0
.end method

.method public encrypt(Ljava/lang/String;[B)[B
    .registers 4
    .param p1, "str"    # Ljava/lang/String;
    .param p2, "bArr"    # [B
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "str",
            "bArr"
        }
    .end annotation

    .line 14
    sget-object v0, Ljava/nio/charset/StandardCharsets;->UTF_8:Ljava/nio/charset/Charset;

    invoke-virtual {p1, v0}, Ljava/lang/String;->getBytes(Ljava/nio/charset/Charset;)[B

    move-result-object v0

    invoke-static {v0, p2}, Lcom/github/megatronking/stringfog/xor/StringFogImpl;->xor([B[B)[B

    move-result-object v0

    return-object v0
.end method

.method public shouldFog(Ljava/lang/String;)Z
    .registers 3
    .param p1, "str"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "str"
        }
    .end annotation

    .line 9
    const/4 v0, 0x1

    return v0
.end method
