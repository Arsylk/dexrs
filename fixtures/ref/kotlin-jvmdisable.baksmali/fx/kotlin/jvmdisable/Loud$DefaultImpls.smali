.class public final Lfx/kotlin/jvmdisable/Loud$DefaultImpls;
.super Ljava/lang/Object;
.source "Defaults.kt"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/kotlin/jvmdisable/Loud;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "DefaultImpls"
.end annotation

.annotation runtime Lkotlin/Metadata;
    k = 0x3
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x330
.end annotation


# direct methods
.method public static getTitle(Lfx/kotlin/jvmdisable/Loud;)Ljava/lang/String;
    .registers 2

    move-object v0, p0

    check-cast v0, Lfx/kotlin/jvmdisable/Named;

    invoke-static {v0}, Lfx/kotlin/jvmdisable/Named$DefaultImpls;->getTitle(Lfx/kotlin/jvmdisable/Named;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static greet(Lfx/kotlin/jvmdisable/Loud;Ljava/lang/String;)Ljava/lang/String;
    .registers 4
    .param p0, "$this"    # Lfx/kotlin/jvmdisable/Loud;
    .param p1, "other"    # Ljava/lang/String;

    const-string v0, "other"

    invoke-static {p1, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 40
    invoke-static {p0, p1}, Lfx/kotlin/jvmdisable/Named$DefaultImpls;->greet(Lfx/kotlin/jvmdisable/Named;Ljava/lang/String;)Ljava/lang/String;

    move-result-object v0

    new-instance v1, Ljava/lang/StringBuilder;

    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v1, "!"

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static shout(Lfx/kotlin/jvmdisable/Loud;)Ljava/lang/String;
    .registers 2

    move-object v0, p0

    check-cast v0, Lfx/kotlin/jvmdisable/Named;

    invoke-static {v0}, Lfx/kotlin/jvmdisable/Named$DefaultImpls;->shout(Lfx/kotlin/jvmdisable/Named;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
