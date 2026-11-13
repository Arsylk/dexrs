.class public Lmj/Dec;
.super Ljava/lang/Object;
.source "Dec.java"


# static fields
.field private static a:[J


# direct methods
.method static constructor <clinit>()V
    .registers 4

    .line 21
    const/4 v0, 0x3

    new-array v0, v0, [J

    sput-object v0, Lmj/Dec;->a:[J

    .line 24
    sget-object v0, Lmj/Dec;->a:[J

    const/4 v1, 0x0

    const-wide/32 v2, 0x1b085896

    aput-wide v2, v0, v1

    .line 25
    sget-object v0, Lmj/Dec;->a:[J

    const/4 v1, 0x1

    const-wide/32 v2, 0x65219cf0

    aput-wide v2, v0, v1

    .line 26
    sget-object v0, Lmj/Dec;->a:[J

    const/4 v1, 0x2

    const-wide/32 v2, 0x40bd13c4

    aput-wide v2, v0, v1

    .line 27
    return-void
.end method

.method public constructor <init>()V
    .registers 1

    .line 20
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static a([B)Ljava/lang/String;
    .registers 8
    .param p0, "arr"    # [B
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "arr"
        }
    .end annotation

    .line 30
    sget-object v0, Lmj/Dec;->a:[J

    .line 31
    .local v0, "t":[J
    const/4 v1, 0x0

    aget-wide v1, v0, v1

    long-to-int v2, v1

    const v1, 0x1b085896

    xor-int/2addr v1, v2

    .line 32
    .local v1, "from":I
    array-length v2, p0

    const/4 v3, 0x1

    aget-wide v3, v0, v3

    long-to-int v4, v3

    const v3, 0x65219ce0

    xor-int/2addr v3, v4

    sub-int/2addr v2, v3

    invoke-static {p0, v1, v2}, Lmj/Dec;->cut([BII)[B

    move-result-object v2

    .line 34
    .local v2, "data":[B
    :try_start_0
    const-string v3, "AES/ECB/PKCS5Padding"

    invoke-static {v3}, Ljavax/crypto/Cipher;->getInstance(Ljava/lang/String;)Ljavax/crypto/Cipher;

    move-result-object v3

    .line 35
    .local v3, "cipher":Ljavax/crypto/Cipher;
    sget-object v4, Lmj/Dec;->a:[J

    const/4 v5, 0x2

    aget-wide v5, v4, v5

    long-to-int v4, v5

    const v5, 0x40bd13c6

    xor-int/2addr v4, v5

    invoke-static {p0}, Lmj/Dec;->key([B)Ljava/security/Key;

    move-result-object v5

    invoke-virtual {v3, v4, v5}, Ljavax/crypto/Cipher;->init(ILjava/security/Key;)V

    .line 36
    new-instance v4, Ljava/lang/String;

    invoke-virtual {v3, v2}, Ljavax/crypto/Cipher;->doFinal([B)[B

    move-result-object v5

    sget-object v6, Ljava/nio/charset/StandardCharsets;->UTF_8:Ljava/nio/charset/Charset;

    invoke-direct {v4, v5, v6}, Ljava/lang/String;-><init>([BLjava/nio/charset/Charset;)V
    :try_end_0
    .catch Ljava/security/GeneralSecurityException; {:try_start_0 .. :try_end_0} :catch_0

    return-object v4

    .line 37
    .end local v3    # "cipher":Ljavax/crypto/Cipher;
    :catch_0
    move-exception v3

    .line 38
    .local v3, "e":Ljava/security/GeneralSecurityException;
    const/4 v4, 0x0

    return-object v4
.end method

.method private static cut([BII)[B
    .registers 9
    .param p0, "arr"    # [B
    .param p1, "from"    # I
    .param p2, "to"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "arr",
            "from",
            "to"
        }
    .end annotation

    .line 49
    const/4 v0, 0x0

    if-ltz p1, :cond_2

    if-lt p2, p1, :cond_2

    array-length v1, p0

    if-le p2, v1, :cond_0

    goto :goto_1

    .line 52
    :cond_0
    sub-int v1, p2, p1

    .line 53
    .local v1, "n":I
    new-array v2, v1, [B

    .line 54
    .local v2, "out":[B
    sget-object v3, Lmj/Dec;->a:[J

    aget-wide v4, v3, v0

    long-to-int v0, v4

    const v3, 0x1b085896

    xor-int/2addr v0, v3

    .local v0, "i":I
    :goto_0
    if-ge v0, v1, :cond_1

    .line 55
    add-int v3, p1, v0

    aget-byte v3, p0, v3

    aput-byte v3, v2, v0

    .line 54
    add-int/lit8 v0, v0, 0x1

    goto :goto_0

    .line 57
    .end local v0    # "i":I
    :cond_1
    return-object v2

    .line 50
    .end local v1    # "n":I
    .end local v2    # "out":[B
    :cond_2
    :goto_1
    new-array v0, v0, [B

    return-object v0
.end method

.method private static key([B)Ljava/security/Key;
    .registers 6
    .param p0, "arr"    # [B
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "arr"
        }
    .end annotation

    .line 44
    new-instance v0, Ljavax/crypto/spec/SecretKeySpec;

    array-length v1, p0

    sget-object v2, Lmj/Dec;->a:[J

    const/4 v3, 0x1

    aget-wide v3, v2, v3

    long-to-int v2, v3

    const v3, 0x65219ce0

    xor-int/2addr v2, v3

    sub-int/2addr v1, v2

    array-length v2, p0

    invoke-static {p0, v1, v2}, Lmj/Dec;->cut([BII)[B

    move-result-object v1

    const-string v2, "AES"

    invoke-direct {v0, v1, v2}, Ljavax/crypto/spec/SecretKeySpec;-><init>([BLjava/lang/String;)V

    return-object v0
.end method
