# com.mistral.jon's decryptor shape: Cipher.init with a key of a type the evaluator does not
# model, a framework callback edge (DEOBF 4.2) every <clinit> reaches.
.class public final Lc/Dec;
.super Ljava/lang/Object;

.method public static key()Ljava/security/Key;
    .registers 3
    const/16 v0, 0x10
    new-array v0, v0, [B
    new-instance v1, Ljavax/crypto/spec/SecretKeySpec;
    const-string v2, "AES"
    invoke-direct {v1, v0, v2}, Ljavax/crypto/spec/SecretKeySpec;-><init>([BLjava/lang/String;)V
    return-object v1
.end method

.method public static a([B)Ljava/lang/String;
    .registers 4
    const-string v0, "AES/ECB/PKCS5Padding"
    invoke-static {v0}, Ljavax/crypto/Cipher;->getInstance(Ljava/lang/String;)Ljavax/crypto/Cipher;
    move-result-object v0
    invoke-static {}, Lc/Dec;->key()Ljava/security/Key;
    move-result-object v2
    const/4 v1, 0x2
    invoke-virtual {v0, v1, v2}, Ljavax/crypto/Cipher;->init(ILjava/security/Key;)V
    invoke-virtual {v0, p0}, Ljavax/crypto/Cipher;->doFinal([B)[B
    move-result-object v1
    new-instance v0, Ljava/lang/String;
    invoke-direct {v0, v1}, Ljava/lang/String;-><init>([B)V
    return-object v0
.end method
