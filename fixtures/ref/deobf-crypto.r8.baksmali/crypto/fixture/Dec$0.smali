.class public abstract synthetic Lcrypto/fixture/Dec$0;
.super Ljava/lang/Object;
.source "SourceFile"


# direct methods
.method public static bridge synthetic m()Ljava/util/Base64$Decoder;
    .registers 1

    invoke-static {}, Ljava/util/Base64;->getDecoder()Ljava/util/Base64$Decoder;

    move-result-object v0

    return-object v0
.end method

.method public static bridge synthetic m(Ljava/util/Base64$Decoder;)[B
    .registers 2

    const-string v0, "ZGVmZ2hpamtsbW5vcHFycw=="

    invoke-virtual {p0, v0}, Ljava/util/Base64$Decoder;->decode(Ljava/lang/String;)[B

    move-result-object p0

    return-object p0
.end method

.method public static bridge synthetic m(Ljava/util/Base64$Decoder;Ljava/lang/String;)[B
    .registers 2

    invoke-virtual {p0, p1}, Ljava/util/Base64$Decoder;->decode(Ljava/lang/String;)[B

    move-result-object p0

    return-object p0
.end method

.method public static bridge synthetic m$1(Ljava/util/Base64$Decoder;)[B
    .registers 2

    const-string v0, "AAECAwQFBgcICQoLDA0ODw=="

    invoke-virtual {p0, v0}, Ljava/util/Base64$Decoder;->decode(Ljava/lang/String;)[B

    move-result-object p0

    return-object p0
.end method
