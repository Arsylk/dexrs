.class public final Lfx/kotlin/compose/NoNodes;
.super Landroidx/compose/runtime/AbstractApplier;
.source "Run.kt"


# annotations
.annotation system Ldalvik/annotation/Signature;
    value = {
        "Landroidx/compose/runtime/AbstractApplier<",
        "Lkotlin/Unit;",
        ">;"
    }
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u001e\n\u0002\u0018\u0002\n\u0002\u0018\u0002\n\u0002\u0010\u0002\n\u0002\u0008\u0004\n\u0002\u0010\u0008\n\u0002\u0008\t\n\u0002\u0018\u0002\n\u0000\u0008\u0007\u0018\u00002\u0008\u0012\u0004\u0012\u00020\u00020\u0001B\u0007\u00a2\u0006\u0004\u0008\u0003\u0010\u0004J\u001d\u0010\u0005\u001a\u00020\u00022\u0006\u0010\u0006\u001a\u00020\u00072\u0006\u0010\u0008\u001a\u00020\u0002H\u0016\u00a2\u0006\u0002\u0010\tJ\u001d\u0010\n\u001a\u00020\u00022\u0006\u0010\u0006\u001a\u00020\u00072\u0006\u0010\u0008\u001a\u00020\u0002H\u0016\u00a2\u0006\u0002\u0010\tJ\u0018\u0010\u000b\u001a\u00020\u00022\u0006\u0010\u0006\u001a\u00020\u00072\u0006\u0010\u000c\u001a\u00020\u0007H\u0016J \u0010\r\u001a\u00020\u00022\u0006\u0010\u000e\u001a\u00020\u00072\u0006\u0010\u000f\u001a\u00020\u00072\u0006\u0010\u000c\u001a\u00020\u0007H\u0016J\u0008\u0010\u0010\u001a\u00020\u0002H\u0014\u00ca\u0001\u000c\u0008\u0011\u0012\u0008\u0008\u0012\u0012\u0004\u0008\u0003\u0010\u0000"
    }
    d2 = {
        "Lfx/kotlin/compose/NoNodes;",
        "Landroidx/compose/runtime/AbstractApplier;",
        "",
        "<init>",
        "()V",
        "insertTopDown",
        "index",
        "",
        "instance",
        "(ILkotlin/Unit;)V",
        "insertBottomUp",
        "remove",
        "count",
        "move",
        "from",
        "to",
        "onClear",
        "Landroidx/compose/runtime/internal/StabilityInferred;",
        "parameters"
    }
    k = 0x1
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# static fields
.field public static final $stable:I


# direct methods
.method static constructor <clinit>()V
    .registers 1

    const/16 v0, 0x8

    sput v0, Lfx/kotlin/compose/NoNodes;->$stable:I

    return-void
.end method

.method public constructor <init>()V
    .registers 2

    .line 9
    sget-object v0, Lkotlin/Unit;->INSTANCE:Lkotlin/Unit;

    invoke-direct {p0, v0}, Landroidx/compose/runtime/AbstractApplier;-><init>(Ljava/lang/Object;)V

    return-void
.end method


# virtual methods
.method public bridge synthetic insertBottomUp(ILjava/lang/Object;)V
    .registers 4
    .param p1, "index"    # I
    .param p2, "instance"    # Ljava/lang/Object;

    .line 9
    move-object v0, p2

    check-cast v0, Lkotlin/Unit;

    invoke-virtual {p0, p1, v0}, Lfx/kotlin/compose/NoNodes;->insertBottomUp(ILkotlin/Unit;)V

    return-void
.end method

.method public insertBottomUp(ILkotlin/Unit;)V
    .registers 4
    .param p1, "index"    # I
    .param p2, "instance"    # Lkotlin/Unit;

    const-string v0, "instance"

    invoke-static {p2, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 12
    return-void
.end method

.method public bridge synthetic insertTopDown(ILjava/lang/Object;)V
    .registers 4
    .param p1, "index"    # I
    .param p2, "instance"    # Ljava/lang/Object;

    .line 9
    move-object v0, p2

    check-cast v0, Lkotlin/Unit;

    invoke-virtual {p0, p1, v0}, Lfx/kotlin/compose/NoNodes;->insertTopDown(ILkotlin/Unit;)V

    return-void
.end method

.method public insertTopDown(ILkotlin/Unit;)V
    .registers 4
    .param p1, "index"    # I
    .param p2, "instance"    # Lkotlin/Unit;

    const-string v0, "instance"

    invoke-static {p2, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 10
    return-void
.end method

.method public move(III)V
    .registers 4
    .param p1, "from"    # I
    .param p2, "to"    # I
    .param p3, "count"    # I

    .line 16
    return-void
.end method

.method protected onClear()V
    .registers 1

    .line 18
    return-void
.end method

.method public remove(II)V
    .registers 3
    .param p1, "index"    # I
    .param p2, "count"    # I

    .line 14
    return-void
.end method
