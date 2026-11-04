.class final Lfx/kotlin/coroutines/CoroutinesKt$guarded$1;
.super Lkotlin/coroutines/jvm/internal/ContinuationImpl;
.source "Coroutines.kt"


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lfx/kotlin/coroutines/CoroutinesKt;->guarded(ZLkotlin/coroutines/Continuation;)Ljava/lang/Object;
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
    c = "fx.kotlin.coroutines.CoroutinesKt"
    f = "Coroutines.kt"
    i = {
        0x0,
        0x0,
        0x1,
        0x1
    }
    l = {
        0x2d,
        0x2f
    }
    m = "guarded"
    n = {
        "fail",
        "r",
        "fail",
        "r"
    }
    nl = {
        0x2e,
        0x33
    }
    s = {
        "Z$0",
        "I$0",
        "Z$0",
        "I$0"
    }
    v = 0x2
.end annotation


# instance fields
.field I$0:I

.field I$1:I

.field Z$0:Z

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
            "Lfx/kotlin/coroutines/CoroutinesKt$guarded$1;",
            ">;)V"
        }
    .end annotation

    invoke-direct {p0, p1}, Lkotlin/coroutines/jvm/internal/ContinuationImpl;-><init>(Lkotlin/coroutines/Continuation;)V

    return-void
.end method


# virtual methods
.method public final invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 4

    iput-object p1, p0, Lfx/kotlin/coroutines/CoroutinesKt$guarded$1;->result:Ljava/lang/Object;

    iget v0, p0, Lfx/kotlin/coroutines/CoroutinesKt$guarded$1;->label:I

    const/high16 v1, -0x80000000

    or-int/2addr v0, v1

    iput v0, p0, Lfx/kotlin/coroutines/CoroutinesKt$guarded$1;->label:I

    const/4 v0, 0x0

    move-object v1, p0

    check-cast v1, Lkotlin/coroutines/Continuation;

    invoke-static {v0, v1}, Lfx/kotlin/coroutines/CoroutinesKt;->guarded(ZLkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method
