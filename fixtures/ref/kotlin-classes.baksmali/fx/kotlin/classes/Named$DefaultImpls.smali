.class public final Lfx/kotlin/classes/Named$DefaultImpls;
.super Ljava/lang/Object;
.source "Classes.kt"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/kotlin/classes/Named;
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
.method public static getDisplay(Lfx/kotlin/classes/Named;)Ljava/lang/String;
    .registers 2
    .param p0, "$this"    # Lfx/kotlin/classes/Named;
    .annotation runtime Ljava/lang/Deprecated;
    .end annotation

    .line 92
    # invokes: Lfx/kotlin/classes/Named;->getDisplay()Ljava/lang/String;
    invoke-static {p0}, Lfx/kotlin/classes/Named;->access$getDisplay$jd(Lfx/kotlin/classes/Named;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static greet(Lfx/kotlin/classes/Named;)Ljava/lang/String;
    .registers 2
    .param p0, "$this"    # Lfx/kotlin/classes/Named;
    .annotation runtime Ljava/lang/Deprecated;
    .end annotation

    .line 93
    # invokes: Lfx/kotlin/classes/Named;->greet()Ljava/lang/String;
    invoke-static {p0}, Lfx/kotlin/classes/Named;->access$greet$jd(Lfx/kotlin/classes/Named;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
