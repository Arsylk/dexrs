.class public final Lfx/kotlin/jvmdisable/Loud$DefaultImpls;
.super Ljava/lang/Object;
.source "SourceFile"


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
    .registers 1

    invoke-static {p0}, Lfx/kotlin/jvmdisable/Named$DefaultImpls;->getTitle(Lfx/kotlin/jvmdisable/Named;)Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public static greet(Lfx/kotlin/jvmdisable/Loud;Ljava/lang/String;)Ljava/lang/String;
    .registers 2

    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 40
    invoke-static {p0, p1}, Lfx/kotlin/jvmdisable/Named$DefaultImpls;->greet(Lfx/kotlin/jvmdisable/Named;Ljava/lang/String;)Ljava/lang/String;

    move-result-object p0

    new-instance p1, Ljava/lang/StringBuilder;

    invoke-direct {p1}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {p1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const-string p0, "!"

    invoke-virtual {p1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {p1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public static shout(Lfx/kotlin/jvmdisable/Loud;)Ljava/lang/String;
    .registers 1

    invoke-static {p0}, Lfx/kotlin/jvmdisable/Named$DefaultImpls;->shout(Lfx/kotlin/jvmdisable/Named;)Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method
