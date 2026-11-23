.class final Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2;
.super Lkotlin/coroutines/jvm/internal/SuspendLambda;
.source "CoroutinesX.kt"

# interfaces
.implements Lkotlin/jvm/functions/Function2;


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lfx/kotlin/coroutinesx/CoroutinesXKt;->asyncs(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x18
    name = null
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Lkotlin/coroutines/jvm/internal/SuspendLambda;",
        "Lkotlin/jvm/functions/Function2<",
        "Lkotlinx/coroutines/CoroutineScope;",
        "Lkotlin/coroutines/Continuation<",
        "-",
        "Ljava/lang/Integer;",
        ">;",
        "Ljava/lang/Object;",
        ">;"
    }
.end annotation

.annotation system Ldalvik/annotation/SourceDebugExtension;
    value = "SMAP\nCoroutinesX.kt\nKotlin\n*S Kotlin\n*F\n+ 1 CoroutinesX.kt\nfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2\n+ 2 _Collections.kt\nkotlin/collections/CollectionsKt___CollectionsKt\n*L\n1#1,177:1\n1745#2:178\n1820#2,3:179\n*S KotlinDebug\n*F\n+ 1 CoroutinesX.kt\nfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2\n*L\n61#1:178\n61#1:179,3\n*E\n"
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\n\n\u0000\n\u0002\u0010\u0008\n\u0002\u0018\u0002\u0010\u0000\u001a\u00020\u0001*\u00020\u0002H\n"
    }
    d2 = {
        "<anonymous>",
        "",
        "Lkotlinx/coroutines/CoroutineScope;"
    }
    k = 0x3
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x530
.end annotation

.annotation runtime Lkotlin/coroutines/jvm/internal/DebugMetadata;
    c = "fx.kotlin.coroutinesx.CoroutinesXKt$asyncs$2"
    f = "CoroutinesX.kt"
    i = {
        0x0,
        0x0,
        0x0,
        0x1,
        0x1,
        0x1
    }
    l = {
        0x3e,
        0x3e
    }
    m = "invokeSuspend"
    n = {
        "$this$coroutineScope",
        "one",
        "many",
        "$this$coroutineScope",
        "one",
        "many"
    }
    nl = {
        0x3e,
        -0x1
    }
    s = {
        "L$0",
        "L$1",
        "L$2",
        "L$0",
        "L$1",
        "L$2"
    }
    v = 0x2
.end annotation


# instance fields
.field I$0:I

.field private synthetic L$0:Ljava/lang/Object;

.field L$1:Ljava/lang/Object;

.field L$2:Ljava/lang/Object;

.field label:I


# direct methods
.method constructor <init>(Lkotlin/coroutines/Continuation;)V
    .registers 3
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lkotlin/coroutines/Continuation<",
            "-",
            "Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2;",
            ">;)V"
        }
    .end annotation

    const/4 v0, 0x2

    invoke-direct {p0, v0, p1}, Lkotlin/coroutines/jvm/internal/SuspendLambda;-><init>(ILkotlin/coroutines/Continuation;)V

    return-void
.end method


# virtual methods
.method public final create(Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Lkotlin/coroutines/Continuation;
    .registers 4
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Ljava/lang/Object;",
            "Lkotlin/coroutines/Continuation<",
            "*>;)",
            "Lkotlin/coroutines/Continuation<",
            "Lkotlin/Unit;",
            ">;"
        }
    .end annotation

    new-instance v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2;

    invoke-direct {v0, p2}, Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2;-><init>(Lkotlin/coroutines/Continuation;)V

    iput-object p1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2;->L$0:Ljava/lang/Object;

    check-cast v0, Lkotlin/coroutines/Continuation;

    return-object v0
.end method

.method public bridge synthetic invoke(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 4

    check-cast p1, Lkotlinx/coroutines/CoroutineScope;

    check-cast p2, Lkotlin/coroutines/Continuation;

    invoke-virtual {p0, p1, p2}, Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2;->invoke(Lkotlinx/coroutines/CoroutineScope;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method

.method public final invoke(Lkotlinx/coroutines/CoroutineScope;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;
    .registers 5
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lkotlinx/coroutines/CoroutineScope;",
            "Lkotlin/coroutines/Continuation<",
            "-",
            "Ljava/lang/Integer;",
            ">;)",
            "Ljava/lang/Object;"
        }
    .end annotation

    invoke-virtual {p0, p1, p2}, Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2;->create(Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Lkotlin/coroutines/Continuation;

    move-result-object v0

    check-cast v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2;

    sget-object v1, Lkotlin/Unit;->INSTANCE:Lkotlin/Unit;

    invoke-virtual {v0, v1}, Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2;->invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method

.method public final invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 22
    .param p1, "$result"    # Ljava/lang/Object;

    move-object/from16 v0, p0

    iget-object v1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2;->L$0:Ljava/lang/Object;

    move-object v2, v1

    check-cast v2, Lkotlinx/coroutines/CoroutineScope;

    .local v2, "$this$coroutineScope":Lkotlinx/coroutines/CoroutineScope;
    invoke-static {}, Lkotlin/coroutines/intrinsics/IntrinsicsKt;->getCOROUTINE_SUSPENDED()Ljava/lang/Object;

    move-result-object v1

    .line 59
    iget v3, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2;->label:I

    const/4 v8, 0x2

    packed-switch v3, :pswitch_data_0

    new-instance v1, Ljava/lang/IllegalStateException;

    const-string v3, "call to \'resume\' before \'invoke\' with coroutine"

    invoke-direct {v1, v3}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    throw v1

    :pswitch_0
    iget v1, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2;->I$0:I

    iget-object v3, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2;->L$2:Ljava/lang/Object;

    check-cast v3, Ljava/util/List;

    .local v3, "many":Ljava/util/List;
    iget-object v4, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2;->L$1:Ljava/lang/Object;

    check-cast v4, Lkotlinx/coroutines/Deferred;

    .local v4, "one":Lkotlinx/coroutines/Deferred;
    invoke-static/range {p1 .. p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    move-object/from16 v5, p1

    goto/16 :goto_2

    .end local v3    # "many":Ljava/util/List;
    .end local v4    # "one":Lkotlinx/coroutines/Deferred;
    :pswitch_1
    iget-object v3, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2;->L$2:Ljava/lang/Object;

    check-cast v3, Ljava/util/List;

    .restart local v3    # "many":Ljava/util/List;
    iget-object v4, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2;->L$1:Ljava/lang/Object;

    check-cast v4, Lkotlinx/coroutines/Deferred;

    .restart local v4    # "one":Lkotlinx/coroutines/Deferred;
    invoke-static/range {p1 .. p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    move-object v10, v4

    move-object/from16 v4, p1

    goto/16 :goto_1

    .end local v3    # "many":Ljava/util/List;
    .end local v4    # "one":Lkotlinx/coroutines/Deferred;
    :pswitch_2
    invoke-static/range {p1 .. p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    .line 60
    new-instance v3, Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2$one$1;

    const/4 v9, 0x0

    invoke-direct {v3, v9}, Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2$one$1;-><init>(Lkotlin/coroutines/Continuation;)V

    move-object v5, v3

    check-cast v5, Lkotlin/jvm/functions/Function2;

    const/4 v6, 0x3

    const/4 v7, 0x0

    const/4 v3, 0x0

    const/4 v4, 0x0

    invoke-static/range {v2 .. v7}, Lkotlinx/coroutines/BuildersKt;->async$default(Lkotlinx/coroutines/CoroutineScope;Lkotlin/coroutines/CoroutineContext;Lkotlinx/coroutines/CoroutineStart;Lkotlin/jvm/functions/Function2;ILjava/lang/Object;)Lkotlinx/coroutines/Deferred;

    move-result-object v10

    .line 61
    .local v10, "one":Lkotlinx/coroutines/Deferred;
    new-instance v3, Lkotlin/ranges/IntRange;

    const/4 v4, 0x4

    invoke-direct {v3, v8, v4}, Lkotlin/ranges/IntRange;-><init>(II)V

    move-object v11, v3

    check-cast v11, Ljava/lang/Iterable;

    .local v11, "$this$map$iv":Ljava/lang/Iterable;
    const/4 v12, 0x0

    .line 178
    .local v12, "$i$f$map":I
    new-instance v3, Ljava/util/ArrayList;

    const/16 v4, 0xa

    invoke-static {v11, v4}, Lkotlin/collections/CollectionsKt;->collectionSizeOrDefault(Ljava/lang/Iterable;I)I

    move-result v4

    invoke-direct {v3, v4}, Ljava/util/ArrayList;-><init>(I)V

    move-object v13, v3

    check-cast v13, Ljava/util/Collection;

    .local v13, "destination$iv$iv":Ljava/util/Collection;
    move-object v14, v11

    .local v14, "$this$mapTo$iv$iv":Ljava/lang/Iterable;
    const/4 v15, 0x0

    .line 179
    .local v15, "$i$f$mapTo":I
    invoke-interface {v14}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object v16

    :goto_0
    invoke-interface/range {v16 .. v16}, Ljava/util/Iterator;->hasNext()Z

    move-result v3

    if-eqz v3, :cond_0

    move-object/from16 v3, v16

    check-cast v3, Lkotlin/collections/IntIterator;

    invoke-virtual {v3}, Lkotlin/collections/IntIterator;->nextInt()I

    move-result v17

    .line 180
    .local v17, "item$iv$iv":I
    move/from16 v3, v17

    .local v3, "k":I
    const/16 v18, 0x0

    .line 61
    .local v18, "$i$a$-map-CoroutinesXKt$asyncs$2$many$1":I
    new-instance v4, Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2$many$1$1;

    invoke-direct {v4, v3, v9}, Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2$many$1$1;-><init>(ILkotlin/coroutines/Continuation;)V

    move-object v5, v4

    check-cast v5, Lkotlin/jvm/functions/Function2;

    const/4 v6, 0x3

    const/4 v7, 0x0

    move v4, v3

    .end local v3    # "k":I
    .local v4, "k":I
    const/4 v3, 0x0

    move/from16 v19, v4

    .end local v4    # "k":I
    .local v19, "k":I
    const/4 v4, 0x0

    invoke-static/range {v2 .. v7}, Lkotlinx/coroutines/BuildersKt;->async$default(Lkotlinx/coroutines/CoroutineScope;Lkotlin/coroutines/CoroutineContext;Lkotlinx/coroutines/CoroutineStart;Lkotlin/jvm/functions/Function2;ILjava/lang/Object;)Lkotlinx/coroutines/Deferred;

    move-result-object v3

    .line 180
    .end local v18    # "$i$a$-map-CoroutinesXKt$asyncs$2$many$1":I
    .end local v19    # "k":I
    invoke-interface {v13, v3}, Ljava/util/Collection;->add(Ljava/lang/Object;)Z

    goto :goto_0

    .line 181
    .end local v17    # "item$iv$iv":I
    :cond_0
    nop

    .end local v13    # "destination$iv$iv":Ljava/util/Collection;
    .end local v14    # "$this$mapTo$iv$iv":Ljava/lang/Iterable;
    .end local v15    # "$i$f$mapTo":I
    move-object v3, v13

    check-cast v3, Ljava/util/List;

    .line 178
    nop

    .line 61
    .end local v11    # "$this$map$iv":Ljava/lang/Iterable;
    .end local v12    # "$i$f$map":I
    nop

    .line 62
    .local v3, "many":Ljava/util/List;
    move-object v4, v0

    check-cast v4, Lkotlin/coroutines/Continuation;

    invoke-static {v2}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v5

    iput-object v5, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2;->L$0:Ljava/lang/Object;

    invoke-static {v10}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v5

    iput-object v5, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2;->L$1:Ljava/lang/Object;

    iput-object v3, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2;->L$2:Ljava/lang/Object;

    const/4 v5, 0x1

    iput v5, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2;->label:I

    invoke-interface {v10, v4}, Lkotlinx/coroutines/Deferred;->await(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v4

    if-ne v4, v1, :cond_1

    .line 59
    return-object v1

    .line 62
    :cond_1
    :goto_1
    check-cast v4, Ljava/lang/Number;

    invoke-virtual {v4}, Ljava/lang/Number;->intValue()I

    move-result v4

    move-object v5, v3

    check-cast v5, Ljava/util/Collection;

    move-object v6, v0

    check-cast v6, Lkotlin/coroutines/Continuation;

    invoke-static {v2}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v7

    iput-object v7, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2;->L$0:Ljava/lang/Object;

    invoke-static {v10}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v7

    iput-object v7, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2;->L$1:Ljava/lang/Object;

    invoke-static {v3}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v7

    iput-object v7, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2;->L$2:Ljava/lang/Object;

    iput v4, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2;->I$0:I

    iput v8, v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2;->label:I

    invoke-static {v5, v6}, Lkotlinx/coroutines/AwaitKt;->awaitAll(Ljava/util/Collection;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v5

    if-ne v5, v1, :cond_2

    .line 59
    return-object v1

    .line 62
    :cond_2
    move v1, v4

    move-object v4, v10

    .end local v10    # "one":Lkotlinx/coroutines/Deferred;
    .local v4, "one":Lkotlinx/coroutines/Deferred;
    :goto_2
    check-cast v5, Ljava/lang/Iterable;

    invoke-static {v5}, Lkotlin/collections/CollectionsKt;->sumOfInt(Ljava/lang/Iterable;)I

    move-result v5

    add-int/2addr v1, v5

    invoke-static {v1}, Lkotlin/coroutines/jvm/internal/Boxing;->boxInt(I)Ljava/lang/Integer;

    move-result-object v1

    return-object v1

    nop

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method
