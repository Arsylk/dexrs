.class public final Lpool/Use;
.super Ljava/lang/Object;
.source "Use.java"


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 4
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static isEmulator(Ljava/lang/String;)Z
    .registers 3
    .param p0, "value"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "value"
        }
    .end annotation

    .line 15
    const-wide v0, -0x1a4d4eec10L

    invoke-static {v0, v1}, Lpool/Fog;->s(J)Ljava/lang/String;

    move-result-object v0

    invoke-virtual {p0, v0}, Ljava/lang/String;->contains(Ljava/lang/CharSequence;)Z

    move-result v0

    return v0
.end method

.method public static joined()Ljava/lang/String;
    .registers 3

    .line 19
    const-wide v0, -0x2daf17725fL

    invoke-static {v0, v1}, Lpool/Fog;->s(J)Ljava/lang/String;

    move-result-object v0

    const-wide v1, -0x10eb8665c1L

    invoke-static {v1, v2}, Lpool/Fog;->s(J)Ljava/lang/String;

    move-result-object v1

    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v2, "/"

    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static qemuProp()Ljava/lang/String;
    .registers 2

    .line 7
    const-wide v0, 0x2e25ffff7642208eL    # 2.2118403263011623E-86

    invoke-static {v0, v1}, Lpool/Fog;->s(J)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static tag()Ljava/lang/String;
    .registers 2

    .line 11
    const-wide v0, -0x10eb8665c1L

    invoke-static {v0, v1}, Lpool/Fog;->s(J)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static warmUp()V
    .registers 2

    .line 23
    const-wide v0, 0x2e25ffff7642208eL    # 2.2118403263011623E-86

    invoke-static {v0, v1}, Lpool/Fog;->s(J)Ljava/lang/String;

    .line 24
    return-void
.end method
