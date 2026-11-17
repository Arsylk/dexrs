.class public synthetic Lfw/Late;
.super Ljava/lang/Object;
.source "Late.java"


# direct methods
.method static constructor <clinit>()V
    .registers 2

    .line 13
    sget-object v0, Lfw/Neg;->log:Ljava/lang/String;

    new-instance v1, Ljava/lang/StringBuilder;

    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v1, "Late;"

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    sput-object v0, Lfw/Neg;->log:Ljava/lang/String;

    .line 14
    return-void
.end method

.method public constructor <init>()V
    .registers 1

    .line 11
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static join(IILjava/lang/String;)Ljava/lang/String;
    .registers 4
    .param p0, "off"    # I
    .param p1, "len"    # I
    .param p2, "s"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "off",
            "len",
            "s"
        }
    .end annotation

    .line 22
    invoke-static {p0, p1}, Lfw/Dec;->dec(II)Ljava/lang/String;

    move-result-object v0

    invoke-static {v0, p2}, Lfw/Dec;->cat(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static touch()V
    .registers 0

    .line 18
    return-void
.end method
