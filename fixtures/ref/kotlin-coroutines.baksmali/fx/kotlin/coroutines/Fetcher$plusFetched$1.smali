.class final Lfx/kotlin/coroutines/Fetcher$plusFetched$1;
.super Lkotlin/coroutines/jvm/internal/ContinuationImpl;
.source "Coroutines.kt"


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lfx/kotlin/coroutines/Fetcher;->plusFetched(ILkotlin/coroutines/Continuation;)Ljava/lang/Object;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x18
    name = null
.end annotation

.annotation runtime Lkotlin/Metadata;
    k = 0x3
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x230
.end annotation

.annotation runtime Lkotlin/coroutines/jvm/internal/DebugMetadata;
    c = "fx.kotlin.coroutines.Fetcher"
    f = "Coroutines.kt"
    i = {
        0x0
    }
    l = {
        0x46
    }
    m = "plusFetched"
    n = {
        "$this$plusFetched"
    }
    nl = {
        -0x1
    }
    s = {
        "I$0"
    }
    v = 0x2
.end annotation


# instance fields
.field I$0:I

.field I$1:I

.field label:I

.field synthetic result:Ljava/lang/Object;

.field final synthetic this$0:Lfx/kotlin/coroutines/Fetcher;


# direct methods
.method constructor <init>(Lfx/kotlin/coroutines/Fetcher;Lkotlin/coroutines/Continuation;)V
    .registers 3
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lfx/kotlin/coroutines/Fetcher;",
            "Lkotlin/coroutines/Continuation<",
            "-",
            "Lfx/kotlin/coroutines/Fetcher$plusFetched$1;",
            ">;)V"
        }
    .end annotation

    iput-object p1, p0, Lfx/kotlin/coroutines/Fetcher$plusFetched$1;->this$0:Lfx/kotlin/coroutines/Fetcher;

    invoke-direct {p0, p2}, Lkotlin/coroutines/jvm/internal/ContinuationImpl;-><init>(Lkotlin/coroutines/Continuation;)V

    return-void
.end method


# virtual methods
.method public final invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 5

    iput-object p1, p0, Lfx/kotlin/coroutines/Fetcher$plusFetched$1;->result:Ljava/lang/Object;

    iget v0, p0, Lfx/kotlin/coroutines/Fetcher$plusFetched$1;->label:I

    const/high16 v1, -0x80000000

    or-int/2addr v0, v1

    iput v0, p0, Lfx/kotlin/coroutines/Fetcher$plusFetched$1;->label:I

    iget-object v0, p0, Lfx/kotlin/coroutines/Fetcher$plusFetched$1;->this$0:Lfx/kotlin/coroutines/Fetcher;

    const/4 v1, 0x0

    move-object v2, p0

    check-cast v2, Lkotlin/coroutines/Continuation;

    invoke-virtual {v0, v1, v2}, Lfx/kotlin/coroutines/Fetcher;->plusFetched(ILkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method
