.class final Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;
.super Lkotlin/coroutines/jvm/internal/ContinuationImpl;
.source "CoroutinesX.kt"


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lfx/kotlin/coroutinesx/CoroutinesXKt;->countDown(ILkotlin/coroutines/Continuation;)Ljava/lang/Object;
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
    c = "fx.kotlin.coroutinesx.CoroutinesXKt"
    f = "CoroutinesX.kt"
    i = {
        0x0,
        0x0,
        0x0
    }
    l = {
        0x24
    }
    m = "countDown"
    n = {
        "n",
        "sum",
        "i"
    }
    nl = {
        0x25
    }
    s = {
        "I$0",
        "I$1",
        "I$2"
    }
    v = 0x2
.end annotation


# instance fields
.field I$0:I

.field I$1:I

.field I$2:I

.field label:I

.field synthetic result:Ljava/lang/Object;


# direct methods
.method constructor <init>(Lkotlin/coroutines/Continuation;)V
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lkotlin/coroutines/Continuation<",
            "-",
            "Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;",
            ">;)V"
        }
    .end annotation

    invoke-direct {p0, p1}, Lkotlin/coroutines/jvm/internal/ContinuationImpl;-><init>(Lkotlin/coroutines/Continuation;)V

    return-void
.end method


# virtual methods
.method public final invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 4

    iput-object p1, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;->result:Ljava/lang/Object;

    iget v0, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;->label:I

    const/high16 v1, -0x80000000

    or-int/2addr v0, v1

    iput v0, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$countDown$1;->label:I

    const/4 v0, 0x0

    move-object v1, p0

    check-cast v1, Lkotlin/coroutines/Continuation;

    invoke-static {v0, v1}, Lfx/kotlin/coroutinesx/CoroutinesXKt;->countDown(ILkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method
