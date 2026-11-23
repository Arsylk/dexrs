.class public final Lfx/kotlin/jvmdisable/Mapper$DefaultImpls;
.super Ljava/lang/Object;
.source "Defaults.kt"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/kotlin/jvmdisable/Mapper;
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
.method public static twice(Lfx/kotlin/jvmdisable/Mapper;I)I
    .registers 3
    .param p0, "$this"    # Lfx/kotlin/jvmdisable/Mapper;
    .param p1, "x"    # I

    .line 47
    invoke-interface {p0, p1}, Lfx/kotlin/jvmdisable/Mapper;->map(I)I

    move-result v0

    invoke-interface {p0, v0}, Lfx/kotlin/jvmdisable/Mapper;->map(I)I

    move-result v0

    return v0
.end method
