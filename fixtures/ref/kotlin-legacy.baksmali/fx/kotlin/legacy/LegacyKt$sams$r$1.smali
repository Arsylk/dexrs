.class final Lfx/kotlin/legacy/LegacyKt$sams$r$1;
.super Ljava/lang/Object;
.source "Legacy.kt"

# interfaces
.implements Ljava/lang/Runnable;


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lfx/kotlin/legacy/LegacyKt;->sams(I)Ljava/lang/String;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x18
    name = null
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u0008\n\u0000\n\u0002\u0010\u0002\n\u0000\u0010\u0000\u001a\u00020\u0001H\n\u00a2\u0006\u0002\u0008\u0002"
    }
    d2 = {
        "<anonymous>",
        "",
        "run"
    }
    k = 0x3
    mv = {
        0x2,
        0x0,
        0x0
    }
    xi = 0x530
.end annotation


# instance fields
.field final synthetic $k:I


# direct methods
.method constructor <init>(I)V
    .registers 2

    iput p1, p0, Lfx/kotlin/legacy/LegacyKt$sams$r$1;->$k:I

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public final run()V
    .registers 5

    .line 48
    sget-object v0, Lfx/kotlin/legacy/Store;->INSTANCE:Lfx/kotlin/legacy/Store;

    sget-object v1, Lfx/kotlin/legacy/Mode;->ADD:Lfx/kotlin/legacy/Mode;

    new-instance v2, Lfx/kotlin/legacy/LegacyKt$sams$r$1$1;

    iget v3, p0, Lfx/kotlin/legacy/LegacyKt$sams$r$1;->$k:I

    invoke-direct {v2, v3}, Lfx/kotlin/legacy/LegacyKt$sams$r$1$1;-><init>(I)V

    check-cast v2, Lfx/kotlin/legacy/Op;

    invoke-virtual {v0, v1, v2}, Lfx/kotlin/legacy/Store;->put(Lfx/kotlin/legacy/Mode;Lfx/kotlin/legacy/Op;)V

    return-void
.end method
