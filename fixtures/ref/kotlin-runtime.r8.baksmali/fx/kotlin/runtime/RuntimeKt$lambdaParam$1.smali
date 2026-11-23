.class final Lfx/kotlin/runtime/RuntimeKt$lambdaParam$1;
.super Lkotlin/coroutines/jvm/internal/ContinuationImpl;
.source "SourceFile"


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lfx/kotlin/runtime/RuntimeKt;->lambdaParam(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;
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
    c = "fx.kotlin.runtime.RuntimeKt"
    f = "Runtime.kt"
    i = {
        0x0,
        0x1
    }
    l = {
        0xcb,
        0xcb
    }
    m = "lambdaParam"
    n = {
        "f",
        "f"
    }
    nl = {
        0xcb,
        -0x1
    }
    s = {
        "L$0",
        "L$0"
    }
    v = 0x2
.end annotation


# instance fields
.field I$0:I

.field L$0:Ljava/lang/Object;

.field label:I

.field synthetic result:Ljava/lang/Object;


# direct methods
.method public constructor <init>(Lkotlin/coroutines/Continuation;)V
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lkotlin/coroutines/Continuation<",
            "-",
            "Lfx/kotlin/runtime/RuntimeKt$lambdaParam$1;",
            ">;)V"
        }
    .end annotation

    invoke-direct {p0, p1}, Lkotlin/coroutines/jvm/internal/ContinuationImpl;-><init>(Lkotlin/coroutines/Continuation;)V

    return-void
.end method


# virtual methods
.method public final invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3

    iput-object p1, p0, Lfx/kotlin/runtime/RuntimeKt$lambdaParam$1;->result:Ljava/lang/Object;

    iget p1, p0, Lfx/kotlin/runtime/RuntimeKt$lambdaParam$1;->label:I

    const/high16 v0, -0x80000000

    or-int/2addr p1, v0

    iput p1, p0, Lfx/kotlin/runtime/RuntimeKt$lambdaParam$1;->label:I

    invoke-static {p0}, Lfx/kotlin/runtime/RuntimeKt;->lambdaParam(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;

    move-result-object p0

    return-object p0
.end method
