.class public Lmj/Dec;
.super Ljava/lang/Object;
.source "Dec.java"


# static fields
.field private static a:[J


# direct methods
.method static constructor <clinit>()V
    .registers 4

    const/4 v0, 0x3

    .line 21
    new-array v0, v0, [J

    sput-object v0, Lmj/Dec;->a:[J

    const/4 v1, 0x0

    const-wide/32 v2, 0x1b085896

    .line 24
    aput-wide v2, v0, v1

    const/4 v1, 0x1

    const-wide/32 v2, 0x65219cf0

    .line 25
    aput-wide v2, v0, v1

    const/4 v1, 0x2

    const-wide/32 v2, 0x40bd13c4

    .line 26
    aput-wide v2, v0, v1

    return-void
.end method

.method public constructor <init>()V
    .registers 1

    .line 20
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static a([B)Ljava/lang/String;
    .registers 6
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

    const/4 v1, 0x0

    .line 31
    aget-wide v1, v0, v1

    long-to-int v2, v1

    const v1, 0x1b085896

    xor-int/2addr v1, v2

    .line 32
    array-length v2, p0

    const/4 v3, 0x1

    aget-wide v3, v0, v3

    long-to-int v0, v3

    const v3, 0x65219ce0

    xor-int/2addr v0, v3

    sub-int/2addr v2, v0

    invoke-static {p0, v1, v2}, Lmj/Dec;->cut([BII)[B

    move-result-object v0

    .line 34
    :try_start_0
    const-string v1, "AES/ECB/PKCS5Padding"

    invoke-static {v1}, Ljavax/crypto/Cipher;->getInstance(Ljava/lang/String;)Ljavax/crypto/Cipher;

    move-result-object v1

    .line 35
    sget-object v2, Lmj/Dec;->a:[J

    const/4 v3, 0x2

    aget-wide v3, v2, v3

    long-to-int v2, v3

    const v3, 0x40bd13c6

    xor-int/2addr v2, v3

    invoke-static {p0}, Lmj/Dec;->key([B)Ljava/security/Key;

    move-result-object p0

    invoke-virtual {v1, v2, p0}, Ljavax/crypto/Cipher;->init(ILjava/security/Key;)V

    .line 36
    new-instance p0, Ljava/lang/String;

    invoke-virtual {v1, v0}, Ljavax/crypto/Cipher;->doFinal([B)[B

    move-result-object v0

    sget-object v1, Ljava/nio/charset/StandardCharsets;->UTF_8:Ljava/nio/charset/Charset;

    invoke-direct {p0, v0, v1}, Ljava/lang/String;-><init>([BLjava/nio/charset/Charset;)V
    :try_end_0
    .catch Ljava/security/GeneralSecurityException; {:try_start_0 .. :try_end_0} :catch_0

    return-object p0

    :catch_0
    const/4 p0, 0x0

    return-object p0
.end method

.method private static cut([BII)[B
    .registers 8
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

    const/4 v0, 0x0

    if-ltz p1, :cond_2

    if-lt p2, p1, :cond_2

    .line 49
    array-length v1, p0

    if-le p2, v1, :cond_0

    goto :goto_1

    :cond_0
    sub-int/2addr p2, p1

    .line 53
    new-array v1, p2, [B

    .line 54
    sget-object v2, Lmj/Dec;->a:[J

    aget-wide v3, v2, v0

    long-to-int v0, v3

    const v2, 0x1b085896

    xor-int/2addr v0, v2

    :goto_0
    if-ge v0, p2, :cond_1

    add-int v2, p1, v0

    .line 55
    aget-byte v2, p0, v2

    aput-byte v2, v1, v0

    add-int/lit8 v0, v0, 0x1

    goto :goto_0

    :cond_1
    return-object v1

    .line 50
    :cond_2
    :goto_1
    new-array p0, v0, [B

    return-object p0
.end method

.method private static key([B)Ljava/security/Key;
    .registers 6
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

    move-result-object p0

    const-string v1, "AES"

    invoke-direct {v0, p0, v1}, Ljavax/crypto/spec/SecretKeySpec;-><init>([BLjava/lang/String;)V

    return-object v0
.end method
