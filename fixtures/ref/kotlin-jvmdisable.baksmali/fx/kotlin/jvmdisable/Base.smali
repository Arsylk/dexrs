.class public abstract Lfx/kotlin/jvmdisable/Base;
.super Ljava/lang/Object;
.source "Defaults.kt"

# interfaces
.implements Lfx/kotlin/jvmdisable/Named;


# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u001a\n\u0002\u0018\u0002\n\u0002\u0018\u0002\n\u0002\u0008\u0003\n\u0002\u0010\u0008\n\u0000\n\u0002\u0010\u000e\n\u0002\u0008\u0002\u0008&\u0018\u00002\u00020\u0001B\u0007\u00a2\u0006\u0004\u0008\u0002\u0010\u0003J\u0008\u0010\u0004\u001a\u00020\u0005H&R\u0014\u0010\u0006\u001a\u00020\u00078VX\u0096\u0004\u00a2\u0006\u0006\u001a\u0004\u0008\u0008\u0010\t"
    }
    d2 = {
        "Lfx/kotlin/jvmdisable/Base;",
        "Lfx/kotlin/jvmdisable/Named;",
        "<init>",
        "()V",
        "id",
        "",
        "title",
        "",
        "getTitle",
        "()Ljava/lang/String;"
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

    .line 71
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public getTitle()Ljava/lang/String;
    .registers 5

    .line 75
    invoke-virtual {p0}, Lfx/kotlin/jvmdisable/Base;->id()I

    move-result v0

    invoke-virtual {p0}, Lfx/kotlin/jvmdisable/Base;->getName()Ljava/lang/String;

    move-result-object v1

    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    const-string v3, "#"

    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v2, " "

    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public bridge greet(Ljava/lang/String;)Ljava/lang/String;
    .registers 3
    .param p1, "other"    # Ljava/lang/String;

    .line 71
    invoke-static {p0, p1}, Lfx/kotlin/jvmdisable/Named$DefaultImpls;->greet(Lfx/kotlin/jvmdisable/Named;Ljava/lang/String;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public abstract id()I
.end method

.method public bridge shout()Ljava/lang/String;
    .registers 2

    .line 71
    invoke-static {p0}, Lfx/kotlin/jvmdisable/Named$DefaultImpls;->shout(Lfx/kotlin/jvmdisable/Named;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
