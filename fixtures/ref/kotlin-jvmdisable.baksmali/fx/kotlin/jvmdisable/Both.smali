.class public final Lfx/kotlin/jvmdisable/Both;
.super Ljava/lang/Object;
.source "Defaults.kt"

# interfaces
.implements Lfx/kotlin/jvmdisable/Left;
.implements Lfx/kotlin/jvmdisable/Right;


# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u0014\n\u0002\u0018\u0002\n\u0002\u0018\u0002\n\u0002\u0018\u0002\n\u0002\u0008\u0003\n\u0002\u0010\u000e\u0018\u00002\u00020\u00012\u00020\u0002B\u0007\u00a2\u0006\u0004\u0008\u0003\u0010\u0004J\u0008\u0010\u0005\u001a\u00020\u0006H\u0016"
    }
    d2 = {
        "Lfx/kotlin/jvmdisable/Both;",
        "Lfx/kotlin/jvmdisable/Left;",
        "Lfx/kotlin/jvmdisable/Right;",
        "<init>",
        "()V",
        "side",
        ""
    }
    k = 0x1
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 63
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public bridge depth()I
    .registers 2

    .line 63
    invoke-static {p0}, Lfx/kotlin/jvmdisable/Left$DefaultImpls;->depth(Lfx/kotlin/jvmdisable/Left;)I

    move-result v0

    return v0
.end method

.method public side()Ljava/lang/String;
    .registers 4

    .line 64
    invoke-static {p0}, Lfx/kotlin/jvmdisable/Left$DefaultImpls;->side(Lfx/kotlin/jvmdisable/Left;)Ljava/lang/String;

    move-result-object v0

    invoke-static {p0}, Lfx/kotlin/jvmdisable/Right$DefaultImpls;->side(Lfx/kotlin/jvmdisable/Right;)Ljava/lang/String;

    move-result-object v1

    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v2, "+"

    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
