.class public final Lpool/Use;
.super Ljava/lang/Object;
.source "SourceFile"


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 4
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static isEmulator(Ljava/lang/String;)Z
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "value"
        }
    .end annotation

    const-wide v0, -0x1a4d4eec10L

    .line 15
    invoke-static {v0, v1}, Lpool/Fog;->s(J)Ljava/lang/String;

    move-result-object v0

    invoke-virtual {p0, v0}, Ljava/lang/String;->contains(Ljava/lang/CharSequence;)Z

    move-result p0

    return p0
.end method

.method public static joined()Ljava/lang/String;
    .registers 3

    const-wide v0, -0x2daf17725fL

    .line 19
    invoke-static {v0, v1}, Lpool/Fog;->s(J)Ljava/lang/String;

    move-result-object v0

    const-wide v1, -0x10eb8665c1L

    invoke-static {v1, v2}, Lpool/Fog;->s(J)Ljava/lang/String;

    move-result-object v1

    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const-string v0, "/"

    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v2, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v2}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static qemuProp()Ljava/lang/String;
    .registers 2

    const-wide v0, 0x2e25ffff7642208eL    # 2.2118403263011623E-86

    .line 7
    invoke-static {v0, v1}, Lpool/Fog;->s(J)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static tag()Ljava/lang/String;
    .registers 2

    const-wide v0, -0x10eb8665c1L

    .line 11
    invoke-static {v0, v1}, Lpool/Fog;->s(J)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static warmUp()V
    .registers 2

    const-wide v0, 0x2e25ffff7642208eL    # 2.2118403263011623E-86

    .line 23
    invoke-static {v0, v1}, Lpool/Fog;->s(J)Ljava/lang/String;

    return-void
.end method
