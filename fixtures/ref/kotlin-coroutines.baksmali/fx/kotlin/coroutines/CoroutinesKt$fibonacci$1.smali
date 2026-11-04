.class final Lfx/kotlin/coroutines/CoroutinesKt$fibonacci$1;
.super Lkotlin/coroutines/jvm/internal/RestrictedSuspendLambda;
.source "Coroutines.kt"

# interfaces
.implements Lkotlin/jvm/functions/Function2;


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lfx/kotlin/coroutines/CoroutinesKt;->fibonacci()Lkotlin/sequences/Sequence;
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
    c = "fx.kotlin.coroutines.CoroutinesKt$fibonacci$1"
    f = "Coroutines.kt"
    i = {
        0x0,
        0x0,
        0x0,
        0x1,
        0x1,
        0x1
    }
    l = {
        0x4e,
        0x50
    }
    m = "invokeSuspend"
    n = {
        "$this$sequence",
        "a",
        "b",
        "$this$sequence",
        "a",
        "b"
    }
    nl = {
        0x4f,
        0x51
    }
    s = {
        "L$0",
        "I$0",
        "I$1",
        "L$0",
        "I$0",
        "I$1"
    }
    v = 0x2
.end annotation


# instance fields
.field I$0:I

.field I$1:I

.field private synthetic L$0:Ljava/lang/Object;

.field label:I


# direct methods
.method constructor <init>(Lkotlin/coroutines/Continuation;)V
    .registers 3
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lkotlin/coroutines/Continuation<",
            "-",
            "Lfx/kotlin/coroutines/CoroutinesKt$fibonacci$1;",
            ">;)V"
        }
    .end annotation

    const/4 v0, 0x2

    invoke-direct {p0, v0, p1}, Lkotlin/coroutines/jvm/internal/RestrictedSuspendLambda;-><init>(ILkotlin/coroutines/Continuation;)V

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

    new-instance v0, Lfx/kotlin/coroutines/CoroutinesKt$fibonacci$1;

    invoke-direct {v0, p2}, Lfx/kotlin/coroutines/CoroutinesKt$fibonacci$1;-><init>(Lkotlin/coroutines/Continuation;)V

    iput-object p1, v0, Lfx/kotlin/coroutines/CoroutinesKt$fibonacci$1;->L$0:Ljava/lang/Object;

    check-cast v0, Lkotlin/coroutines/Continuation;

    return-object v0
.end method

.method public bridge synthetic invoke(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 4

    check-cast p1, Lkotlin/sequences/SequenceScope;

    check-cast p2, Lkotlin/coroutines/Continuation;

    invoke-virtual {p0, p1, p2}, Lfx/kotlin/coroutines/CoroutinesKt$fibonacci$1;->invoke(Lkotlin/sequences/SequenceScope;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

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

    invoke-virtual {p0, p1, p2}, Lfx/kotlin/coroutines/CoroutinesKt$fibonacci$1;->create(Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Lkotlin/coroutines/Continuation;

    move-result-object v0

    check-cast v0, Lfx/kotlin/coroutines/CoroutinesKt$fibonacci$1;

    sget-object v1, Lkotlin/Unit;->INSTANCE:Lkotlin/Unit;

    invoke-virtual {v0, v1}, Lfx/kotlin/coroutines/CoroutinesKt$fibonacci$1;->invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method

.method public final invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 10
    .param p1, "$result"    # Ljava/lang/Object;

    iget-object v0, p0, Lfx/kotlin/coroutines/CoroutinesKt$fibonacci$1;->L$0:Ljava/lang/Object;

    check-cast v0, Lkotlin/sequences/SequenceScope;

    .local v0, "$this$sequence":Lkotlin/sequences/SequenceScope;
    invoke-static {}, Lkotlin/coroutines/intrinsics/IntrinsicsKt;->getCOROUTINE_SUSPENDED()Ljava/lang/Object;

    move-result-object v1

    .line 75
    iget v2, p0, Lfx/kotlin/coroutines/CoroutinesKt$fibonacci$1;->label:I

    packed-switch v2, :pswitch_data_0

    .end local p0    # "this":Lfx/kotlin/coroutines/CoroutinesKt$fibonacci$1;
    new-instance v1, Ljava/lang/IllegalStateException;

    const-string v2, "call to \'resume\' before \'invoke\' with coroutine"

    invoke-direct {v1, v2}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    throw v1

    .restart local p0    # "this":Lfx/kotlin/coroutines/CoroutinesKt$fibonacci$1;
    :pswitch_0
    iget v2, p0, Lfx/kotlin/coroutines/CoroutinesKt$fibonacci$1;->I$1:I

    .local v2, "b":I
    iget v3, p0, Lfx/kotlin/coroutines/CoroutinesKt$fibonacci$1;->I$0:I

    .local v3, "a":I
    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    move-object v4, p0

    goto :goto_2

    .end local v2    # "b":I
    .end local v3    # "a":I
    :pswitch_1
    iget v2, p0, Lfx/kotlin/coroutines/CoroutinesKt$fibonacci$1;->I$1:I

    .restart local v2    # "b":I
    iget v3, p0, Lfx/kotlin/coroutines/CoroutinesKt$fibonacci$1;->I$0:I

    .restart local v3    # "a":I
    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    goto :goto_0

    .end local v2    # "b":I
    .end local v3    # "a":I
    :pswitch_2
    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    .line 76
    const/4 v3, 0x0

    .line 77
    .restart local v3    # "a":I
    const/4 v2, 0x1

    .line 78
    .restart local v2    # "b":I
    invoke-static {v3}, Lkotlin/coroutines/jvm/internal/Boxing;->boxInt(I)Ljava/lang/Integer;

    move-result-object v4

    move-object v5, p0

    check-cast v5, Lkotlin/coroutines/Continuation;

    iput-object v0, p0, Lfx/kotlin/coroutines/CoroutinesKt$fibonacci$1;->L$0:Ljava/lang/Object;

    iput v3, p0, Lfx/kotlin/coroutines/CoroutinesKt$fibonacci$1;->I$0:I

    iput v2, p0, Lfx/kotlin/coroutines/CoroutinesKt$fibonacci$1;->I$1:I

    const/4 v6, 0x1

    iput v6, p0, Lfx/kotlin/coroutines/CoroutinesKt$fibonacci$1;->label:I

    invoke-virtual {v0, v4, v5}, Lkotlin/sequences/SequenceScope;->yield(Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v4

    if-ne v4, v1, :cond_0

    .line 75
    return-object v1

    .line 79
    :cond_0
    :goto_0
    move-object v4, p0

    .line 80
    .end local p0    # "this":Lfx/kotlin/coroutines/CoroutinesKt$fibonacci$1;
    .local v4, "this":Lfx/kotlin/coroutines/CoroutinesKt$fibonacci$1;
    :goto_1
    invoke-static {v2}, Lkotlin/coroutines/jvm/internal/Boxing;->boxInt(I)Ljava/lang/Integer;

    move-result-object v5

    move-object v6, v4

    check-cast v6, Lkotlin/coroutines/Continuation;

    iput-object v0, v4, Lfx/kotlin/coroutines/CoroutinesKt$fibonacci$1;->L$0:Ljava/lang/Object;

    iput v3, v4, Lfx/kotlin/coroutines/CoroutinesKt$fibonacci$1;->I$0:I

    iput v2, v4, Lfx/kotlin/coroutines/CoroutinesKt$fibonacci$1;->I$1:I

    const/4 v7, 0x2

    iput v7, v4, Lfx/kotlin/coroutines/CoroutinesKt$fibonacci$1;->label:I

    invoke-virtual {v0, v5, v6}, Lkotlin/sequences/SequenceScope;->yield(Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v5

    if-ne v5, v1, :cond_1

    .line 75
    return-object v1

    .line 81
    :cond_1
    :goto_2
    add-int v5, v3, v2

    .line 82
    .local v5, "next":I
    move v3, v2

    .line 83
    move v2, v5

    .end local v5    # "next":I
    goto :goto_1

    nop

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method
