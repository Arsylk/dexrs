.class public final Lfx/kotlin/jvmdisable/Source$DefaultImpls;
.super Ljava/lang/Object;
.source "Defaults.kt"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/kotlin/jvmdisable/Source;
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
.method public static take(Lfx/kotlin/jvmdisable/Source;I)Ljava/util/List;
    .registers 4
    .param p0, "$this"    # Lfx/kotlin/jvmdisable/Source;
    .param p1, "n"    # I
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "<T:",
            "Ljava/lang/Object;",
            ">(",
            "Lfx/kotlin/jvmdisable/Source<",
            "TT;>;I)",
            "Ljava/util/List<",
            "TT;>;"
        }
    .end annotation

    .line 19
    new-instance v0, Ljava/util/ArrayList;

    invoke-direct {v0}, Ljava/util/ArrayList;-><init>()V

    .line 20
    .local v0, "out":Ljava/util/ArrayList;
    :goto_0
    invoke-virtual {v0}, Ljava/util/ArrayList;->size()I

    move-result v1

    if-ge v1, p1, :cond_1

    .line 21
    invoke-interface {p0}, Lfx/kotlin/jvmdisable/Source;->next()Ljava/lang/Object;

    move-result-object v1

    if-nez v1, :cond_0

    goto :goto_1

    .line 22
    .local v1, "v":Ljava/lang/Object;
    :cond_0
    invoke-virtual {v0, v1}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    goto :goto_0

    .line 24
    .end local v1    # "v":Ljava/lang/Object;
    :cond_1
    :goto_1
    move-object v1, v0

    check-cast v1, Ljava/util/List;

    return-object v1
.end method
