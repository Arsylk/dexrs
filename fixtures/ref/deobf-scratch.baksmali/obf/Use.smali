.class public Lobf/Use;
.super Ljava/lang/Object;
.source "Use.java"


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 4
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static dynamic(Ljava/lang/String;)Ljava/lang/String;
    .registers 2
    .param p0, "runtimeValue"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "runtimeValue"
        }
    .end annotation

    .line 17
    const-string v0, "4b3379"

    invoke-static {p0, v0}, Lobf/Api;->get(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static first()Ljava/lang/String;
    .registers 2

    .line 7
    const-string v0, "2c56172e411028130a2841183f50116b5c1b21561a3f131f245f1d"

    const-string v1, "4b3379"

    invoke-static {v0, v1}, Lobf/Api;->get(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static second()Ljava/lang/String;
    .registers 2

    .line 12
    const-string v0, "09345a153f5d5a3a5c0371491f231919305516714a13255c"

    const-string v1, "7a5139"

    invoke-static {v0, v1}, Lobf/Api;->get(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
