.class public final Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$$inlined$filter$1$2$1;
.super Lkotlin/coroutines/jvm/internal/ContinuationImpl;


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$$inlined$filter$1$2;->emit(Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = null
.end annotation

.annotation runtime Lkotlin/Metadata;
    k = 0x3
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation

.annotation runtime Lkotlin/coroutines/jvm/internal/DebugMetadata;
    c = "fx.kotlin.coroutinesx.CoroutinesXKt$flows$$inlined$filter$1$2"
    f = "CoroutinesX.kt"
    i = {
        0x0,
        0x0,
        0x0,
        0x0
    }
    l = {
        0x32
    }
    m = "emit"
    n = {
        "value",
        "$completion",
        "value",
        "$this$filter_u24lambda_u240"
    }
    nl = {
        0x34
    }
    s = {
        "L$0",
        "L$1",
        "L$2",
        "L$3"
    }
    v = 0x2
.end annotation


# instance fields
.field L$0:Ljava/lang/Object;

.field L$1:Ljava/lang/Object;

.field L$2:Ljava/lang/Object;

.field L$3:Ljava/lang/Object;

.field label:I

.field synthetic result:Ljava/lang/Object;

.field final synthetic this$0:Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$$inlined$filter$1$2;


# direct methods
.method public constructor <init>(Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$$inlined$filter$1$2;Lkotlin/coroutines/Continuation;)V
    .registers 3

    iput-object p1, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$$inlined$filter$1$2$1;->this$0:Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$$inlined$filter$1$2;

    invoke-direct {p0, p2}, Lkotlin/coroutines/jvm/internal/ContinuationImpl;-><init>(Lkotlin/coroutines/Continuation;)V

    return-void
.end method


# virtual methods
.method public final invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 5

    iput-object p1, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$$inlined$filter$1$2$1;->result:Ljava/lang/Object;

    iget v0, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$$inlined$filter$1$2$1;->label:I

    const/high16 v1, -0x80000000

    or-int/2addr v0, v1

    iput v0, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$$inlined$filter$1$2$1;->label:I

    iget-object v0, p0, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$$inlined$filter$1$2$1;->this$0:Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$$inlined$filter$1$2;

    const/4 v1, 0x0

    move-object v2, p0

    check-cast v2, Lkotlin/coroutines/Continuation;

    invoke-virtual {v0, v1, v2}, Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$$inlined$filter$1$2;->emit(Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method
