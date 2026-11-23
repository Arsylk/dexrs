.class final Lfx/kotlin/coroutinesx/CoroutinesXKt$await$2$1;
.super Ljava/lang/Object;
.source "CoroutinesX.kt"

# interfaces
.implements Lkotlin/jvm/functions/Function1;


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lfx/kotlin/coroutinesx/CoroutinesXKt;->await(Lfx/kotlin/coroutinesx/Service;ILkotlin/coroutines/Continuation;)Ljava/lang/Object;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x18
    name = null
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Ljava/lang/Object;",
        "Lkotlin/jvm/functions/Function1<",
        "Ljava/lang/Throwable;",
        "Lkotlin/Unit;",
        ">;"
    }
.end annotation

.annotation runtime Lkotlin/Metadata;
    k = 0x3
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x530
.end annotation


# static fields
.field public static final INSTANCE:Lfx/kotlin/coroutinesx/CoroutinesXKt$await$2$1;


# direct methods
.method static constructor <clinit>()V
    .registers 1

    new-instance v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$await$2$1;

    invoke-direct {v0}, Lfx/kotlin/coroutinesx/CoroutinesXKt$await$2$1;-><init>()V

    sput-object v0, Lfx/kotlin/coroutinesx/CoroutinesXKt$await$2$1;->INSTANCE:Lfx/kotlin/coroutinesx/CoroutinesXKt$await$2$1;

    return-void
.end method

.method constructor <init>()V
    .registers 1

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public bridge synthetic invoke(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3
    .param p1, "p1"    # Ljava/lang/Object;

    .line 141
    move-object v0, p1

    check-cast v0, Ljava/lang/Throwable;

    invoke-virtual {p0, v0}, Lfx/kotlin/coroutinesx/CoroutinesXKt$await$2$1;->invoke(Ljava/lang/Throwable;)V

    sget-object v0, Lkotlin/Unit;->INSTANCE:Lkotlin/Unit;

    return-object v0
.end method

.method public final invoke(Ljava/lang/Throwable;)V
    .registers 2
    .param p1, "it"    # Ljava/lang/Throwable;

    .line 141
    return-void
.end method
