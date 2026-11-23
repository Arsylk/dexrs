.class public final Lfx/kotlin/jvmdisable/Left$DefaultImpls;
.super Ljava/lang/Object;
.source "SourceFile"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/kotlin/jvmdisable/Left;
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
.method public static depth(Lfx/kotlin/jvmdisable/Left;)I
    .registers 1

    const/4 p0, 0x1

    return p0
.end method

.method public static side(Lfx/kotlin/jvmdisable/Left;)Ljava/lang/String;
    .registers 1

    .line 30
    const-string p0, "left"

    return-object p0
.end method
