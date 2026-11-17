.class public final Lak/Dec;
.super Ljava/lang/Object;
.source "Dec.java"


# static fields
.field private static final CIPHERS:Ljava/util/Map;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "Ljava/util/Map<",
            "Ljava/lang/String;",
            "Ljavax/crypto/Cipher;",
            ">;"
        }
    .end annotation
.end field


# direct methods
.method static constructor <clinit>()V
    .registers 1

    .line 22
    new-instance v0, Ljava/util/HashMap;

    invoke-direct {v0}, Ljava/util/HashMap;-><init>()V

    sput-object v0, Lak/Dec;->CIPHERS:Ljava/util/Map;

    return-void
.end method

.method private constructor <init>()V
    .registers 1

    .line 24
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 25
    return-void
.end method

.method public static a([B)Ljava/lang/String;
    .registers 6
    .param p0, "blob"    # [B
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "blob"
        }
    .end annotation

    .line 45
    :try_start_0
    array-length v0, p0

    const/16 v1, 0x10

    sub-int/2addr v0, v1

    .line 46
    .local v0, "n":I
    const-string v2, "AES/ECB/PKCS5Padding"

    invoke-static {v2}, Lak/Dec;->cipher(Ljava/lang/String;)Ljavax/crypto/Cipher;

    move-result-object v2

    .line 47
    .local v2, "c":Ljavax/crypto/Cipher;
    monitor-enter v2
    :try_end_0
    .catch Ljava/security/GeneralSecurityException; {:try_start_0 .. :try_end_0} :catch_1
    .catch Ljava/lang/RuntimeException; {:try_start_0 .. :try_end_0} :catch_0

    .line 48
    :try_start_1
    new-instance v3, Ljavax/crypto/spec/SecretKeySpec;

    const-string v4, "AES"

    invoke-direct {v3, p0, v0, v1, v4}, Ljavax/crypto/spec/SecretKeySpec;-><init>([BIILjava/lang/String;)V

    const/4 v1, 0x2

    invoke-virtual {v2, v1, v3}, Ljavax/crypto/Cipher;->init(ILjava/security/Key;)V

    .line 49
    new-instance v1, Ljava/lang/String;

    const/4 v3, 0x0

    invoke-virtual {v2, p0, v3, v0}, Ljavax/crypto/Cipher;->doFinal([BII)[B

    move-result-object v3

    sget-object v4, Ljava/nio/charset/StandardCharsets;->UTF_8:Ljava/nio/charset/Charset;

    invoke-direct {v1, v3, v4}, Ljava/lang/String;-><init>([BLjava/nio/charset/Charset;)V

    monitor-exit v2

    return-object v1

    .line 50
    :catchall_0
    move-exception v1

    monitor-exit v2
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    .end local p0    # "blob":[B
    :try_start_2
    throw v1
    :try_end_2
    .catch Ljava/security/GeneralSecurityException; {:try_start_2 .. :try_end_2} :catch_1
    .catch Ljava/lang/RuntimeException; {:try_start_2 .. :try_end_2} :catch_0

    .line 51
    .end local v0    # "n":I
    .end local v2    # "c":Ljavax/crypto/Cipher;
    .restart local p0    # "blob":[B
    :catch_0
    move-exception v0

    goto :goto_0

    :catch_1
    move-exception v0

    .line 52
    .local v0, "e":Ljava/lang/Exception;
    :goto_0
    const/4 v1, 0x0

    return-object v1
.end method

.method public static b([B)Ljava/lang/String;
    .registers 6
    .param p0, "blob"    # [B
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "blob"
        }
    .end annotation

    .line 63
    :try_start_0
    array-length v0, p0

    const/16 v1, 0x10

    sub-int/2addr v0, v1

    .line 64
    .local v0, "n":I
    const-string v2, "AES/ECB/PKCS5Padding"

    invoke-static {v2}, Lak/Dec;->cipher(Ljava/lang/String;)Ljavax/crypto/Cipher;

    move-result-object v2

    .line 66
    .local v2, "c":Ljavax/crypto/Cipher;
    monitor-enter v2
    :try_end_0
    .catch Ljava/security/GeneralSecurityException; {:try_start_0 .. :try_end_0} :catch_1
    .catch Ljava/lang/RuntimeException; {:try_start_0 .. :try_end_0} :catch_0

    .line 67
    :try_start_1
    new-instance v3, Ljavax/crypto/spec/SecretKeySpec;

    const-string v4, "AES"

    invoke-direct {v3, p0, v0, v1, v4}, Ljavax/crypto/spec/SecretKeySpec;-><init>([BIILjava/lang/String;)V

    const/4 v1, 0x2

    invoke-virtual {v2, v1, v3}, Ljavax/crypto/Cipher;->init(ILjava/security/Key;)V

    .line 68
    const/4 v1, 0x0

    invoke-virtual {v2, p0, v1, v0}, Ljavax/crypto/Cipher;->doFinal([BII)[B

    move-result-object v1

    .line 69
    .local v1, "plain":[B
    monitor-exit v2
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    .line 70
    const/4 v3, 0x0

    .local v3, "i":I
    :goto_0
    :try_start_2
    array-length v4, v1

    if-ge v3, v4, :cond_0

    .line 71
    aget-byte v4, v1, v3

    xor-int/lit8 v4, v4, 0x60

    int-to-byte v4, v4

    aput-byte v4, v1, v3

    .line 70
    add-int/lit8 v3, v3, 0x1

    goto :goto_0

    .line 73
    .end local v3    # "i":I
    :cond_0
    new-instance v3, Ljava/lang/String;

    sget-object v4, Ljava/nio/charset/StandardCharsets;->UTF_8:Ljava/nio/charset/Charset;

    invoke-direct {v3, v1, v4}, Ljava/lang/String;-><init>([BLjava/nio/charset/Charset;)V
    :try_end_2
    .catch Ljava/security/GeneralSecurityException; {:try_start_2 .. :try_end_2} :catch_1
    .catch Ljava/lang/RuntimeException; {:try_start_2 .. :try_end_2} :catch_0

    return-object v3

    .line 69
    .end local v1    # "plain":[B
    :catchall_0
    move-exception v1

    :try_start_3
    monitor-exit v2
    :try_end_3
    .catchall {:try_start_3 .. :try_end_3} :catchall_0

    .end local p0    # "blob":[B
    :try_start_4
    throw v1
    :try_end_4
    .catch Ljava/security/GeneralSecurityException; {:try_start_4 .. :try_end_4} :catch_1
    .catch Ljava/lang/RuntimeException; {:try_start_4 .. :try_end_4} :catch_0

    .line 74
    .end local v0    # "n":I
    .end local v2    # "c":Ljavax/crypto/Cipher;
    .restart local p0    # "blob":[B
    :catch_0
    move-exception v0

    goto :goto_1

    :catch_1
    move-exception v0

    .line 75
    .local v0, "e":Ljava/lang/Exception;
    :goto_1
    const/4 v1, 0x0

    return-object v1
.end method

.method private static cipher(Ljava/lang/String;)Ljavax/crypto/Cipher;
    .registers 4
    .param p0, "transformation"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "transformation"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/security/GeneralSecurityException;
        }
    .end annotation

    .line 29
    sget-object v0, Lak/Dec;->CIPHERS:Ljava/util/Map;

    monitor-enter v0

    .line 30
    :try_start_0
    sget-object v1, Lak/Dec;->CIPHERS:Ljava/util/Map;

    invoke-interface {v1, p0}, Ljava/util/Map;->get(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v1

    check-cast v1, Ljavax/crypto/Cipher;

    .line 31
    .local v1, "c":Ljavax/crypto/Cipher;
    if-nez v1, :cond_0

    .line 32
    invoke-static {p0}, Ljavax/crypto/Cipher;->getInstance(Ljava/lang/String;)Ljavax/crypto/Cipher;

    move-result-object v2

    move-object v1, v2

    .line 33
    sget-object v2, Lak/Dec;->CIPHERS:Ljava/util/Map;

    invoke-interface {v2, p0, v1}, Ljava/util/Map;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    .line 35
    :cond_0
    monitor-exit v0

    return-object v1

    .line 36
    .end local v1    # "c":Ljavax/crypto/Cipher;
    :catchall_0
    move-exception v1

    monitor-exit v0
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    throw v1
.end method
