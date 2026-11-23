.class public final Lfx/kotlin/jvmdisable/Counter;
.super Ljava/lang/Object;
.source "Defaults.kt"

# interfaces
.implements Lfx/kotlin/jvmdisable/Source;


# annotations
.annotation system Ldalvik/annotation/Signature;
    value = {
        "Ljava/lang/Object;",
        "Lfx/kotlin/jvmdisable/Source<",
        "Ljava/lang/Integer;",
        ">;"
    }
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u0010\n\u0002\u0018\u0002\n\u0002\u0018\u0002\n\u0002\u0010\u0008\n\u0002\u0008\u0005\u0018\u00002\u0008\u0012\u0004\u0012\u00020\u00020\u0001B\u000f\u0012\u0006\u0010\u0003\u001a\u00020\u0002\u00a2\u0006\u0004\u0008\u0004\u0010\u0005J\u000f\u0010\u0006\u001a\u0004\u0018\u00010\u0002H\u0016\u00a2\u0006\u0002\u0010\u0007R\u000e\u0010\u0003\u001a\u00020\u0002X\u0082\u000e\u00a2\u0006\u0002\n\u0000"
    }
    d2 = {
        "Lfx/kotlin/jvmdisable/Counter;",
        "Lfx/kotlin/jvmdisable/Source;",
        "",
        "i",
        "<init>",
        "(I)V",
        "next",
        "()Ljava/lang/Integer;"
    }
    k = 0x1
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# instance fields
.field private i:I


# direct methods
.method public constructor <init>(I)V
    .registers 2
    .param p1, "i"    # I

    .line 59
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput p1, p0, Lfx/kotlin/jvmdisable/Counter;->i:I

    return-void
.end method


# virtual methods
.method public next()Ljava/lang/Integer;
    .registers 3

    .line 60
    iget v0, p0, Lfx/kotlin/jvmdisable/Counter;->i:I

    if-lez v0, :cond_0

    iget v0, p0, Lfx/kotlin/jvmdisable/Counter;->i:I

    add-int/lit8 v1, v0, -0x1

    iput v1, p0, Lfx/kotlin/jvmdisable/Counter;->i:I

    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v0

    goto :goto_0

    :cond_0
    const/4 v0, 0x0

    :goto_0
    return-object v0
.end method

.method public bridge synthetic next()Ljava/lang/Object;
    .registers 2

    .line 59
    invoke-virtual {p0}, Lfx/kotlin/jvmdisable/Counter;->next()Ljava/lang/Integer;

    move-result-object v0

    return-object v0
.end method

.method public bridge take(I)Ljava/util/List;
    .registers 3
    .param p1, "n"    # I
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(I)",
            "Ljava/util/List<",
            "Ljava/lang/Integer;",
            ">;"
        }
    .end annotation

    .line 59
    invoke-static {p0, p1}, Lfx/kotlin/jvmdisable/Source$DefaultImpls;->take(Lfx/kotlin/jvmdisable/Source;I)Ljava/util/List;

    move-result-object v0

    return-object v0
.end method
