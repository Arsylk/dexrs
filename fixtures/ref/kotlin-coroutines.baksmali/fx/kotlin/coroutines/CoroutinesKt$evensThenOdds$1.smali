.class final Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;
.super Lkotlin/coroutines/jvm/internal/RestrictedSuspendLambda;
.source "Coroutines.kt"

# interfaces
.implements Lkotlin/jvm/functions/Function2;


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lfx/kotlin/coroutines/CoroutinesKt;->evensThenOdds(I)Lkotlin/sequences/Sequence;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x18
    name = null
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Lkotlin/coroutines/jvm/internal/RestrictedSuspendLambda;",
        "Lkotlin/jvm/functions/Function2<",
        "Lkotlin/sequences/SequenceScope<",
        "-",
        "Ljava/lang/Integer;",
        ">;",
        "Lkotlin/coroutines/Continuation<",
        "-",
        "Lkotlin/Unit;",
        ">;",
        "Ljava/lang/Object;",
        ">;"
    }
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u000e\n\u0000\n\u0002\u0010\u0002\n\u0002\u0018\u0002\n\u0002\u0010\u0008\u0010\u0000\u001a\u00020\u0001*\u0008\u0012\u0004\u0012\u00020\u00030\u0002H\n"
    }
    d2 = {
        "<anonymous>",
        "",
        "Lkotlin/sequences/SequenceScope;",
        ""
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
    c = "fx.kotlin.coroutines.CoroutinesKt$evensThenOdds$1"
    f = "Coroutines.kt"
    i = {
        0x0,
        0x0,
        0x1,
        0x2
    }
    l = {
        0x58,
        0x59,
        0x5a
    }
    m = "invokeSuspend"
    n = {
        "$this$sequence",
        "i",
        "$this$sequence",
        "$this$sequence"
    }
    nl = {
        0x59,
        0x5a,
        0x5b
    }
    s = {
        "L$0",
        "I$0",
        "L$0",
        "L$0"
    }
    v = 0x2
.end annotation


# instance fields
.field final synthetic $n:I

.field I$0:I

.field I$1:I

.field I$2:I

.field private synthetic L$0:Ljava/lang/Object;

.field label:I


# direct methods
.method constructor <init>(ILkotlin/coroutines/Continuation;)V
    .registers 4
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(I",
            "Lkotlin/coroutines/Continuation<",
            "-",
            "Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;",
            ">;)V"
        }
    .end annotation

    iput p1, p0, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->$n:I

    const/4 v0, 0x2

    invoke-direct {p0, v0, p2}, Lkotlin/coroutines/jvm/internal/RestrictedSuspendLambda;-><init>(ILkotlin/coroutines/Continuation;)V

    return-void
.end method


# virtual methods
.method public final create(Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Lkotlin/coroutines/Continuation;
    .registers 5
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

    new-instance v0, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;

    iget v1, p0, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->$n:I

    invoke-direct {v0, v1, p2}, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;-><init>(ILkotlin/coroutines/Continuation;)V

    iput-object p1, v0, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->L$0:Ljava/lang/Object;

    check-cast v0, Lkotlin/coroutines/Continuation;

    return-object v0
.end method

.method public bridge synthetic invoke(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 4

    check-cast p1, Lkotlin/sequences/SequenceScope;

    check-cast p2, Lkotlin/coroutines/Continuation;

    invoke-virtual {p0, p1, p2}, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->invoke(Lkotlin/sequences/SequenceScope;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method

.method public final invoke(Lkotlin/sequences/SequenceScope;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;
    .registers 5
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lkotlin/sequences/SequenceScope<",
            "-",
            "Ljava/lang/Integer;",
            ">;",
            "Lkotlin/coroutines/Continuation<",
            "-",
            "Lkotlin/Unit;",
            ">;)",
            "Ljava/lang/Object;"
        }
    .end annotation

    invoke-virtual {p0, p1, p2}, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->create(Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Lkotlin/coroutines/Continuation;

    move-result-object v0

    check-cast v0, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;

    sget-object v1, Lkotlin/Unit;->INSTANCE:Lkotlin/Unit;

    invoke-virtual {v0, v1}, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method

.method public final invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 12
    .param p1, "$result"    # Ljava/lang/Object;

    iget-object v0, p0, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->L$0:Ljava/lang/Object;

    check-cast v0, Lkotlin/sequences/SequenceScope;

    .local v0, "$this$sequence":Lkotlin/sequences/SequenceScope;
    invoke-static {}, Lkotlin/coroutines/intrinsics/IntrinsicsKt;->getCOROUTINE_SUSPENDED()Ljava/lang/Object;

    move-result-object v1

    .line 87
    iget v2, p0, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->label:I

    const/4 v3, 0x1

    const/4 v4, 0x2

    packed-switch v2, :pswitch_data_0

    .end local p0    # "this":Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;
    new-instance v1, Ljava/lang/IllegalStateException;

    const-string v2, "call to \'resume\' before \'invoke\' with coroutine"

    invoke-direct {v1, v2}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    throw v1

    .restart local p0    # "this":Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;
    :pswitch_0
    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    move-object v7, p0

    goto/16 :goto_3

    :pswitch_1
    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    move-object v7, p0

    goto/16 :goto_2

    :pswitch_2
    iget v2, p0, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->I$2:I

    iget v5, p0, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->I$1:I

    iget v6, p0, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->I$0:I

    .local v6, "i":I
    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    move-object v7, p0

    goto :goto_1

    .end local v6    # "i":I
    :pswitch_3
    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    .line 88
    const/4 v2, 0x0

    iget v5, p0, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->$n:I

    invoke-static {v2, v5}, Lkotlin/ranges/RangesKt;->until(II)Lkotlin/ranges/IntRange;

    move-result-object v2

    check-cast v2, Lkotlin/ranges/IntProgression;

    invoke-static {v2, v4}, Lkotlin/ranges/RangesKt;->step(Lkotlin/ranges/IntProgression;I)Lkotlin/ranges/IntProgression;

    move-result-object v2

    invoke-virtual {v2}, Lkotlin/ranges/IntProgression;->getFirst()I

    move-result v5

    .local v5, "i":I
    invoke-virtual {v2}, Lkotlin/ranges/IntProgression;->getLast()I

    move-result v6

    invoke-virtual {v2}, Lkotlin/ranges/IntProgression;->getStep()I

    move-result v2

    if-lez v2, :cond_0

    if-le v5, v6, :cond_1

    :cond_0
    if-gez v2, :cond_3

    if-gt v6, v5, :cond_3

    :cond_1
    move v7, v6

    move v6, v5

    move v5, v7

    move-object v7, p0

    .end local v5    # "i":I
    .end local p0    # "this":Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;
    .restart local v6    # "i":I
    .local v7, "this":Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;
    :goto_0
    invoke-static {v6}, Lkotlin/coroutines/jvm/internal/Boxing;->boxInt(I)Ljava/lang/Integer;

    move-result-object v8

    move-object v9, v7

    check-cast v9, Lkotlin/coroutines/Continuation;

    iput-object v0, v7, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->L$0:Ljava/lang/Object;

    iput v6, v7, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->I$0:I

    iput v5, v7, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->I$1:I

    iput v2, v7, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->I$2:I

    iput v3, v7, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->label:I

    invoke-virtual {v0, v8, v9}, Lkotlin/sequences/SequenceScope;->yield(Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v8

    if-ne v8, v1, :cond_2

    .line 87
    return-object v1

    .line 88
    :cond_2
    :goto_1
    if-eq v6, v5, :cond_4

    add-int/2addr v6, v2

    goto :goto_0

    .line 89
    .end local v6    # "i":I
    .end local v7    # "this":Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;
    :cond_3
    move-object v7, p0

    .restart local v7    # "this":Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;
    :cond_4
    iget v2, v7, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->$n:I

    invoke-static {v3, v2}, Lkotlin/ranges/RangesKt;->until(II)Lkotlin/ranges/IntRange;

    move-result-object v2

    check-cast v2, Lkotlin/ranges/IntProgression;

    invoke-static {v2, v4}, Lkotlin/ranges/RangesKt;->step(Lkotlin/ranges/IntProgression;I)Lkotlin/ranges/IntProgression;

    move-result-object v2

    check-cast v2, Ljava/lang/Iterable;

    invoke-static {v2}, Lkotlin/collections/CollectionsKt;->toList(Ljava/lang/Iterable;)Ljava/util/List;

    move-result-object v2

    check-cast v2, Ljava/lang/Iterable;

    move-object v3, v7

    check-cast v3, Lkotlin/coroutines/Continuation;

    iput-object v0, v7, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->L$0:Ljava/lang/Object;

    iput v4, v7, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->label:I

    invoke-virtual {v0, v2, v3}, Lkotlin/sequences/SequenceScope;->yieldAll(Ljava/lang/Iterable;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v2

    if-ne v2, v1, :cond_5

    .line 87
    return-object v1

    .line 90
    :cond_5
    :goto_2
    invoke-static {}, Lfx/kotlin/coroutines/CoroutinesKt;->fibonacci()Lkotlin/sequences/Sequence;

    move-result-object v2

    const/4 v3, 0x3

    invoke-static {v2, v3}, Lkotlin/sequences/SequencesKt;->take(Lkotlin/sequences/Sequence;I)Lkotlin/sequences/Sequence;

    move-result-object v2

    move-object v4, v7

    check-cast v4, Lkotlin/coroutines/Continuation;

    invoke-static {v0}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v5

    iput-object v5, v7, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->L$0:Ljava/lang/Object;

    iput v3, v7, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->label:I

    invoke-virtual {v0, v2, v4}, Lkotlin/sequences/SequenceScope;->yieldAll(Lkotlin/sequences/Sequence;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v2

    if-ne v2, v1, :cond_6

    .line 87
    return-object v1

    .line 91
    :cond_6
    :goto_3
    sget-object v1, Lkotlin/Unit;->INSTANCE:Lkotlin/Unit;

    return-object v1

    nop

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_3
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method
