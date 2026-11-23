.class public final Lfx/kotlin/compose/NoNodes;
.super Landroidx/compose/runtime/AbstractApplier;
.source "SourceFile"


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
.field public static final $stable:I = 0x8


# direct methods
.method public constructor <init>()V
    .registers 2

    .line 9
    sget-object v0, Lkotlin/Unit;->INSTANCE:Lkotlin/Unit;

    invoke-direct {p0, v0}, Landroidx/compose/runtime/AbstractApplier;-><init>(Ljava/lang/Object;)V

    return-void
.end method


# virtual methods
.method public bridge synthetic insertBottomUp(ILjava/lang/Object;)V
    .registers 3

    .line 9
    check-cast p2, Lkotlin/Unit;

    invoke-virtual {p0, p1, p2}, Lfx/kotlin/compose/NoNodes;->insertBottomUp(ILkotlin/Unit;)V

    return-void
.end method

.method public insertBottomUp(ILkotlin/Unit;)V
    .registers 3

    invoke-virtual {p2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    return-void
.end method

.method public bridge synthetic insertTopDown(ILjava/lang/Object;)V
    .registers 3

    .line 9
    check-cast p2, Lkotlin/Unit;

    invoke-virtual {p0, p1, p2}, Lfx/kotlin/compose/NoNodes;->insertTopDown(ILkotlin/Unit;)V

    return-void
.end method

.method public insertTopDown(ILkotlin/Unit;)V
    .registers 3

    invoke-virtual {p2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    return-void
.end method

.method public move(III)V
    .registers 4

    return-void
.end method

.method public onClear()V
    .registers 1

    return-void
.end method

.method public remove(II)V
    .registers 3

    return-void
.end method
