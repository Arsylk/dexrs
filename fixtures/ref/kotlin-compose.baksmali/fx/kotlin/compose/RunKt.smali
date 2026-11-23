.class public final Lfx/kotlin/compose/RunKt;
.super Ljava/lang/Object;
.source "Run.kt"


# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\n\n\u0000\n\u0002\u0010 \n\u0002\u0010\u000e\u001a\u000c\u0010\u0000\u001a\u0008\u0012\u0004\u0012\u00020\u00020\u0001"
    }
    d2 = {
        "compose",
        "",
        ""
    }
    k = 0x2
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# direct methods
.method public static final compose()Ljava/util/List;
    .registers 3
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Ljava/util/List<",
            "Ljava/lang/String;",
            ">;"
        }
    .end annotation

    .line 29
    new-instance v0, Landroidx/compose/runtime/Recomposer;

    sget-object v1, Lkotlin/coroutines/EmptyCoroutineContext;->INSTANCE:Lkotlin/coroutines/EmptyCoroutineContext;

    check-cast v1, Lkotlin/coroutines/CoroutineContext;

    invoke-direct {v0, v1}, Landroidx/compose/runtime/Recomposer;-><init>(Lkotlin/coroutines/CoroutineContext;)V

    .line 30
    .local v0, "recomposer":Landroidx/compose/runtime/Recomposer;
    new-instance v1, Lfx/kotlin/compose/NoNodes;

    invoke-direct {v1}, Lfx/kotlin/compose/NoNodes;-><init>()V

    check-cast v1, Landroidx/compose/runtime/Applier;

    move-object v2, v0

    check-cast v2, Landroidx/compose/runtime/CompositionContext;

    invoke-static {v1, v2}, Landroidx/compose/runtime/CompositionKt;->Composition(Landroidx/compose/runtime/Applier;Landroidx/compose/runtime/CompositionContext;)Landroidx/compose/runtime/Composition;

    move-result-object v1

    .line 31
    .local v1, "composition":Landroidx/compose/runtime/Composition;
    sget-object v2, Lfx/kotlin/compose/ComposableSingletons$RunKt;->INSTANCE:Lfx/kotlin/compose/ComposableSingletons$RunKt;

    invoke-virtual {v2}, Lfx/kotlin/compose/ComposableSingletons$RunKt;->getLambda$389457094$main()Lkotlin/jvm/functions/Function2;

    move-result-object v2

    invoke-interface {v1, v2}, Landroidx/compose/runtime/Composition;->setContent(Lkotlin/jvm/functions/Function2;)V

    .line 32
    invoke-interface {v1}, Landroidx/compose/runtime/Composition;->dispose()V

    .line 33
    invoke-virtual {v0}, Landroidx/compose/runtime/Recomposer;->cancel()V

    .line 34
    sget-object v2, Lfx/kotlin/compose/Sink;->INSTANCE:Lfx/kotlin/compose/Sink;

    invoke-virtual {v2}, Lfx/kotlin/compose/Sink;->getLines()Ljava/util/List;

    move-result-object v2

    check-cast v2, Ljava/lang/Iterable;

    invoke-static {v2}, Lkotlin/collections/CollectionsKt;->toList(Ljava/lang/Iterable;)Ljava/util/List;

    move-result-object v2

    return-object v2
.end method
