.class final Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;
.super Lkotlin/coroutines/jvm/internal/RestrictedSuspendLambda;
.source "SourceFile"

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
.method public constructor <init>(ILkotlin/coroutines/Continuation;)V
    .registers 3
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

    const/4 p1, 0x2

    invoke-direct {p0, p1, p2}, Lkotlin/coroutines/jvm/internal/RestrictedSuspendLambda;-><init>(ILkotlin/coroutines/Continuation;)V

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

    new-instance v0, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;

    iget p0, p0, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->$n:I

    invoke-direct {v0, p0, p2}, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;-><init>(ILkotlin/coroutines/Continuation;)V

    iput-object p1, v0, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->L$0:Ljava/lang/Object;

    return-object v0
.end method

.method public bridge synthetic invoke(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3

    check-cast p1, Lkotlin/sequences/SequenceScope;

    check-cast p2, Lkotlin/coroutines/Continuation;

    invoke-virtual {p0, p1, p2}, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->invoke(Lkotlin/sequences/SequenceScope;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object p0

    return-object p0
.end method

.method public final invoke(Lkotlin/sequences/SequenceScope;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;
    .registers 3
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

    move-result-object p0

    check-cast p0, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;

    sget-object p1, Lkotlin/Unit;->INSTANCE:Lkotlin/Unit;

    invoke-virtual {p0, p1}, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object p0

    return-object p0
.end method

.method public final invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 10

    iget-object v0, p0, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->L$0:Ljava/lang/Object;

    check-cast v0, Lkotlin/sequences/SequenceScope;

    invoke-static {}, Lkotlin/coroutines/intrinsics/IntrinsicsKt;->getCOROUTINE_SUSPENDED()Ljava/lang/Object;

    move-result-object v1

    .line 87
    iget v2, p0, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->label:I

    const/4 v3, 0x3

    const/4 v4, 0x1

    const/4 v5, 0x2

    if-eqz v2, :cond_3

    if-eq v2, v4, :cond_2

    if-eq v2, v5, :cond_1

    if-ne v2, v3, :cond_0

    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    goto/16 :goto_3

    :cond_0
    new-instance p0, Ljava/lang/IllegalStateException;

    const-string p1, "call to \'resume\' before \'invoke\' with coroutine"

    invoke-direct {p0, p1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    throw p0

    :cond_1
    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    goto :goto_2

    :cond_2
    iget v2, p0, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->I$2:I

    iget v6, p0, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->I$1:I

    iget v7, p0, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->I$0:I

    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    goto :goto_1

    :cond_3
    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    const/4 p1, 0x0

    .line 88
    iget v2, p0, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->$n:I

    invoke-static {p1, v2}, Lkotlin/ranges/RangesKt;->until(II)Lkotlin/ranges/IntRange;

    move-result-object p1

    invoke-static {p1, v5}, Lkotlin/ranges/RangesKt;->step(Lkotlin/ranges/IntProgression;I)Lkotlin/ranges/IntProgression;

    move-result-object p1

    invoke-virtual {p1}, Lkotlin/ranges/IntProgression;->getFirst()I

    move-result v2

    invoke-virtual {p1}, Lkotlin/ranges/IntProgression;->getLast()I

    move-result v6

    invoke-virtual {p1}, Lkotlin/ranges/IntProgression;->getStep()I

    move-result p1

    if-lez p1, :cond_4

    if-le v2, v6, :cond_5

    :cond_4
    if-gez p1, :cond_6

    if-gt v6, v2, :cond_6

    :cond_5
    move v7, v2

    move v2, p1

    :goto_0
    invoke-static {v7}, Lkotlin/coroutines/jvm/internal/Boxing;->boxInt(I)Ljava/lang/Integer;

    move-result-object p1

    iput-object v0, p0, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->L$0:Ljava/lang/Object;

    iput v7, p0, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->I$0:I

    iput v6, p0, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->I$1:I

    iput v2, p0, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->I$2:I

    iput v4, p0, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->label:I

    invoke-virtual {v0, p1, p0}, Lkotlin/sequences/SequenceScope;->yield(Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object p1

    if-eq p1, v1, :cond_7

    :goto_1
    if-eq v7, v6, :cond_6

    add-int/2addr v7, v2

    goto :goto_0

    .line 89
    :cond_6
    iget p1, p0, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->$n:I

    invoke-static {v4, p1}, Lkotlin/ranges/RangesKt;->until(II)Lkotlin/ranges/IntRange;

    move-result-object p1

    invoke-static {p1, v5}, Lkotlin/ranges/RangesKt;->step(Lkotlin/ranges/IntProgression;I)Lkotlin/ranges/IntProgression;

    move-result-object p1

    invoke-static {p1}, Lkotlin/collections/CollectionsKt;->toList(Ljava/lang/Iterable;)Ljava/util/List;

    move-result-object p1

    iput-object v0, p0, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->L$0:Ljava/lang/Object;

    iput v5, p0, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->label:I

    invoke-virtual {v0, p1, p0}, Lkotlin/sequences/SequenceScope;->yieldAll(Ljava/lang/Iterable;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object p1

    if-eq p1, v1, :cond_7

    .line 90
    :goto_2
    invoke-static {}, Lfx/kotlin/coroutines/CoroutinesKt;->fibonacci()Lkotlin/sequences/Sequence;

    move-result-object p1

    invoke-static {p1, v3}, Lkotlin/sequences/SequencesKt;->take(Lkotlin/sequences/Sequence;I)Lkotlin/sequences/Sequence;

    move-result-object p1

    invoke-static {v0}, Lkotlin/coroutines/jvm/internal/SpillingKt;->nullOutSpilledVariable(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v2

    iput-object v2, p0, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->L$0:Ljava/lang/Object;

    iput v3, p0, Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->label:I

    invoke-virtual {v0, p1, p0}, Lkotlin/sequences/SequenceScope;->yieldAll(Lkotlin/sequences/Sequence;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object p0

    if-ne p0, v1, :cond_8

    :cond_7
    return-object v1

    .line 91
    :cond_8
    :goto_3
    sget-object p0, Lkotlin/Unit;->INSTANCE:Lkotlin/Unit;

    return-object p0
.end method
