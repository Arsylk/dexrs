.class final Lfx/kotlin/legacy/LegacyKt$lambdas$bump$1;
.super Lkotlin/jvm/internal/Lambda;
.source "Legacy.kt"

# interfaces
.implements Lkotlin/jvm/functions/Function0;


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lfx/kotlin/legacy/LegacyKt;->lambdas(I)Ljava/lang/String;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x18
    name = null
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Lkotlin/jvm/internal/Lambda;",
        "Lkotlin/jvm/functions/Function0<",
        "Lkotlin/Unit;",
        ">;"
    }
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u0008\n\u0000\n\u0002\u0010\u0002\n\u0000\u0010\u0000\u001a\u00020\u0001H\n\u00a2\u0006\u0002\u0008\u0002"
    }
    d2 = {
        "<anonymous>",
        "",
        "invoke"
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
.field final synthetic $counter:Lkotlin/jvm/internal/Ref$IntRef;

.field final synthetic $k:I


# direct methods
.method constructor <init>(Lkotlin/jvm/internal/Ref$IntRef;I)V
    .registers 4

    iput-object p1, p0, Lfx/kotlin/legacy/LegacyKt$lambdas$bump$1;->$counter:Lkotlin/jvm/internal/Ref$IntRef;

    iput p2, p0, Lfx/kotlin/legacy/LegacyKt$lambdas$bump$1;->$k:I

    const/4 v0, 0x0

    invoke-direct {p0, v0}, Lkotlin/jvm/internal/Lambda;-><init>(I)V

    return-void
.end method


# virtual methods
.method public bridge synthetic invoke()Ljava/lang/Object;
    .registers 2

    .line 37
    invoke-virtual {p0}, Lfx/kotlin/legacy/LegacyKt$lambdas$bump$1;->invoke()V

    sget-object v0, Lkotlin/Unit;->INSTANCE:Lkotlin/Unit;

    return-object v0
.end method

.method public final invoke()V
    .registers 4

    .line 37
    iget-object v0, p0, Lfx/kotlin/legacy/LegacyKt$lambdas$bump$1;->$counter:Lkotlin/jvm/internal/Ref$IntRef;

    iget-object v1, p0, Lfx/kotlin/legacy/LegacyKt$lambdas$bump$1;->$counter:Lkotlin/jvm/internal/Ref$IntRef;

    iget v1, v1, Lkotlin/jvm/internal/Ref$IntRef;->element:I

    iget v2, p0, Lfx/kotlin/legacy/LegacyKt$lambdas$bump$1;->$k:I

    add-int/2addr v1, v2

    iput v1, v0, Lkotlin/jvm/internal/Ref$IntRef;->element:I

    return-void
.end method
