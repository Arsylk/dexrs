.class public interface abstract Lfx/kotlin/classes/Named;
.super Ljava/lang/Object;
.source "Classes.kt"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/kotlin/classes/Named$DefaultImpls;
    }
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u0016\n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0000\n\u0002\u0010\u000e\n\u0002\u0008\u0006\n\u0002\u0010\u0008\u0008f\u0018\u00002\u00020\u0001J\u0008\u0010\u0008\u001a\u00020\u0003H\u0016J\u0008\u0010\t\u001a\u00020\nH&R\u0012\u0010\u0002\u001a\u00020\u0003X\u00a6\u0004\u00a2\u0006\u0006\u001a\u0004\u0008\u0004\u0010\u0005R\u0014\u0010\u0006\u001a\u00020\u00038VX\u0096\u0004\u00a2\u0006\u0006\u001a\u0004\u0008\u0007\u0010\u0005\u00c0\u0006\u0003"
    }
    d2 = {
        "Lfx/kotlin/classes/Named;",
        "",
        "name",
        "",
        "getName",
        "()Ljava/lang/String;",
        "display",
        "getDisplay",
        "greet",
        "id",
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
.method public static synthetic access$getDisplay$jd(Lfx/kotlin/classes/Named;)Ljava/lang/String;
    .registers 2
    .param p0, "$this"    # Lfx/kotlin/classes/Named;

    .line 90
    invoke-super {p0}, Lfx/kotlin/classes/Named;->getDisplay()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static synthetic access$greet$jd(Lfx/kotlin/classes/Named;)Ljava/lang/String;
    .registers 2
    .param p0, "$this"    # Lfx/kotlin/classes/Named;

    .line 90
    invoke-super {p0}, Lfx/kotlin/classes/Named;->greet()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method


# virtual methods
.method public getDisplay()Ljava/lang/String;
    .registers 4

    .line 92
    invoke-interface {p0}, Lfx/kotlin/classes/Named;->getName()Ljava/lang/String;

    move-result-object v0

    new-instance v1, Ljava/lang/StringBuilder;

    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    const-string v2, "["

    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v1, "]"

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public abstract getName()Ljava/lang/String;
.end method

.method public greet()Ljava/lang/String;
    .registers 4

    .line 93
    invoke-interface {p0}, Lfx/kotlin/classes/Named;->getName()Ljava/lang/String;

    move-result-object v0

    new-instance v1, Ljava/lang/StringBuilder;

    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    const-string v2, "hi "

    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public abstract id()I
.end method
