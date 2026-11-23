.class final Lfx/kotlin/legacy/LegacyKt$sams$r$1$1;
.super Ljava/lang/Object;
.source "Legacy.kt"

# interfaces
.implements Lfx/kotlin/legacy/Op;


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lfx/kotlin/legacy/LegacyKt$sams$r$1;->run()V
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x18
    name = null
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\n\n\u0000\n\u0002\u0010\u0008\n\u0002\u0008\u0003\u0010\u0000\u001a\u00020\u00012\u0006\u0010\u0002\u001a\u00020\u00012\u0006\u0010\u0003\u001a\u00020\u0001H\n\u00a2\u0006\u0002\u0008\u0004"
    }
    d2 = {
        "<anonymous>",
        "",
        "a",
        "b",
        "apply"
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

    iput p1, p0, Lfx/kotlin/legacy/LegacyKt$sams$r$1$1;->$k:I

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public final apply(II)I
    .registers 5
    .param p1, "a"    # I
    .param p2, "b"    # I

    .line 48
    add-int v0, p1, p2

    iget v1, p0, Lfx/kotlin/legacy/LegacyKt$sams$r$1$1;->$k:I

    add-int/2addr v0, v1

    return v0
.end method
