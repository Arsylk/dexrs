.class final Lfx/kotlin/coroutines/CoroutinesKt$countdown$1;
.super Lkotlin/coroutines/jvm/internal/RestrictedSuspendLambda;
.source "Coroutines.kt"

# interfaces
.implements Lkotlin/jvm/functions/Function2;


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lfx/kotlin/coroutines/CoroutinesKt;->countdown(I)Ljava/util/Iterator;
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
    c = "fx.kotlin.coroutines.CoroutinesKt$countdown$1"
    f = "Coroutines.kt"
    i = {
        0x0,
        0x0
    }
    l = {
        0x60
    }
    m = "invokeSuspend"
    n = {
        "$this$iterator",
        "i"
    }
    nl = {
        0x61
    }
    s = {
        "L$0",
        "I$0"
    }
    v = 0x2
.end annotation


# instance fields
.field final synthetic $from:I

.field I$0:I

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
            "Lfx/kotlin/coroutines/CoroutinesKt$countdown$1;",
            ">;)V"
        }
    .end annotation

    iput p1, p0, Lfx/kotlin/coroutines/CoroutinesKt$countdown$1;->$from:I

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

    new-instance v0, Lfx/kotlin/coroutines/CoroutinesKt$countdown$1;

    iget v1, p0, Lfx/kotlin/coroutines/CoroutinesKt$countdown$1;->$from:I

    invoke-direct {v0, v1, p2}, Lfx/kotlin/coroutines/CoroutinesKt$countdown$1;-><init>(ILkotlin/coroutines/Continuation;)V

    iput-object p1, v0, Lfx/kotlin/coroutines/CoroutinesKt$countdown$1;->L$0:Ljava/lang/Object;

    check-cast v0, Lkotlin/coroutines/Continuation;

    return-object v0
.end method

.method public bridge synthetic invoke(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 4

    check-cast p1, Lkotlin/sequences/SequenceScope;

    check-cast p2, Lkotlin/coroutines/Continuation;

    invoke-virtual {p0, p1, p2}, Lfx/kotlin/coroutines/CoroutinesKt$countdown$1;->invoke(Lkotlin/sequences/SequenceScope;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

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

    invoke-virtual {p0, p1, p2}, Lfx/kotlin/coroutines/CoroutinesKt$countdown$1;->create(Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Lkotlin/coroutines/Continuation;

    move-result-object v0

    check-cast v0, Lfx/kotlin/coroutines/CoroutinesKt$countdown$1;

    sget-object v1, Lkotlin/Unit;->INSTANCE:Lkotlin/Unit;

    invoke-virtual {v0, v1}, Lfx/kotlin/coroutines/CoroutinesKt$countdown$1;->invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method

.method public final invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 9
    .param p1, "$result"    # Ljava/lang/Object;

    iget-object v0, p0, Lfx/kotlin/coroutines/CoroutinesKt$countdown$1;->L$0:Ljava/lang/Object;

    check-cast v0, Lkotlin/sequences/SequenceScope;

    .local v0, "$this$iterator":Lkotlin/sequences/SequenceScope;
    invoke-static {}, Lkotlin/coroutines/intrinsics/IntrinsicsKt;->getCOROUTINE_SUSPENDED()Ljava/lang/Object;

    move-result-object v1

    .line 94
    iget v2, p0, Lfx/kotlin/coroutines/CoroutinesKt$countdown$1;->label:I

    packed-switch v2, :pswitch_data_0

    .end local p0    # "this":Lfx/kotlin/coroutines/CoroutinesKt$countdown$1;
    new-instance v1, Ljava/lang/IllegalStateException;

    const-string v2, "call to \'resume\' before \'invoke\' with coroutine"

    invoke-direct {v1, v2}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    throw v1

    .restart local p0    # "this":Lfx/kotlin/coroutines/CoroutinesKt$countdown$1;
    :pswitch_0
    iget v2, p0, Lfx/kotlin/coroutines/CoroutinesKt$countdown$1;->I$0:I

    .local v2, "i":I
    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    move-object v3, p0

    goto :goto_1

    .end local v2    # "i":I
    :pswitch_1
    invoke-static {p1}, Lkotlin/ResultKt;->throwOnFailure(Ljava/lang/Object;)V

    .line 95
    iget v2, p0, Lfx/kotlin/coroutines/CoroutinesKt$countdown$1;->$from:I

    move-object v3, p0

    .line 96
    .end local p0    # "this":Lfx/kotlin/coroutines/CoroutinesKt$countdown$1;
    .restart local v2    # "i":I
    .local v3, "this":Lfx/kotlin/coroutines/CoroutinesKt$countdown$1;
    :goto_0
    if-lez v2, :cond_1

    add-int/lit8 v4, v2, -0x1

    .end local v2    # "i":I
    .local v4, "i":I
    invoke-static {v2}, Lkotlin/coroutines/jvm/internal/Boxing;->boxInt(I)Ljava/lang/Integer;

    move-result-object v2

    move-object v5, v3

    check-cast v5, Lkotlin/coroutines/Continuation;

    iput-object v0, v3, Lfx/kotlin/coroutines/CoroutinesKt$countdown$1;->L$0:Ljava/lang/Object;

    iput v4, v3, Lfx/kotlin/coroutines/CoroutinesKt$countdown$1;->I$0:I

    const/4 v6, 0x1

    iput v6, v3, Lfx/kotlin/coroutines/CoroutinesKt$countdown$1;->label:I

    invoke-virtual {v0, v2, v5}, Lkotlin/sequences/SequenceScope;->yield(Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v2

    if-ne v2, v1, :cond_0

    .line 94
    return-object v1

    .line 96
    :cond_0
    move v2, v4

    .end local v4    # "i":I
    .restart local v2    # "i":I
    :goto_1
    goto :goto_0

    .line 97
    :cond_1
    sget-object v1, Lkotlin/Unit;->INSTANCE:Lkotlin/Unit;

    return-object v1

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method
