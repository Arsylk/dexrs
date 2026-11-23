.class public final Lfx/kotlin/compose/ComposableSingletons$LambdasKt;
.super Ljava/lang/Object;
.source "Lambdas.kt"


# annotations
.annotation runtime Lkotlin/Metadata;
    k = 0x3
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# static fields
.field public static final INSTANCE:Lfx/kotlin/compose/ComposableSingletons$LambdasKt;

.field private static lambda$-1401184416:Lkotlin/jvm/functions/Function2;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "Lkotlin/jvm/functions/Function2<",
            "Landroidx/compose/runtime/Composer;",
            "Ljava/lang/Integer;",
            "Lkotlin/Unit;",
            ">;"
        }
    .end annotation
.end field

.field private static lambda$-335625733:Lkotlin/jvm/functions/Function2;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "Lkotlin/jvm/functions/Function2<",
            "Landroidx/compose/runtime/Composer;",
            "Ljava/lang/Integer;",
            "Lkotlin/Unit;",
            ">;"
        }
    .end annotation
.end field

.field private static lambda$-438549213:Lkotlin/jvm/functions/Function2;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "Lkotlin/jvm/functions/Function2<",
            "Landroidx/compose/runtime/Composer;",
            "Ljava/lang/Integer;",
            "Lkotlin/Unit;",
            ">;"
        }
    .end annotation
.end field


# direct methods
.method static constructor <clinit>()V
    .registers 3

    new-instance v0, Lfx/kotlin/compose/ComposableSingletons$LambdasKt;

    invoke-direct {v0}, Lfx/kotlin/compose/ComposableSingletons$LambdasKt;-><init>()V

    sput-object v0, Lfx/kotlin/compose/ComposableSingletons$LambdasKt;->INSTANCE:Lfx/kotlin/compose/ComposableSingletons$LambdasKt;

    .line 11
    new-instance v0, Lfx/kotlin/compose/ComposableSingletons$LambdasKt$0;

    invoke-direct {v0}, Lfx/kotlin/compose/ComposableSingletons$LambdasKt$0;-><init>()V

    const v1, -0x14013e05

    const/4 v2, 0x0

    invoke-static {v1, v2, v0}, Landroidx/compose/runtime/internal/ComposableLambdaKt;->composableLambdaInstance(IZLjava/lang/Object;)Landroidx/compose/runtime/internal/ComposableLambda;

    move-result-object v0

    check-cast v0, Lkotlin/jvm/functions/Function2;

    sput-object v0, Lfx/kotlin/compose/ComposableSingletons$LambdasKt;->lambda$-335625733:Lkotlin/jvm/functions/Function2;

    .line 19
    new-instance v0, Lfx/kotlin/compose/ComposableSingletons$LambdasKt$1;

    invoke-direct {v0}, Lfx/kotlin/compose/ComposableSingletons$LambdasKt$1;-><init>()V

    const v1, -0x1a23badd

    invoke-static {v1, v2, v0}, Landroidx/compose/runtime/internal/ComposableLambdaKt;->composableLambdaInstance(IZLjava/lang/Object;)Landroidx/compose/runtime/internal/ComposableLambda;

    move-result-object v0

    check-cast v0, Lkotlin/jvm/functions/Function2;

    sput-object v0, Lfx/kotlin/compose/ComposableSingletons$LambdasKt;->lambda$-438549213:Lkotlin/jvm/functions/Function2;

    .line 37
    new-instance v0, Lfx/kotlin/compose/ComposableSingletons$LambdasKt$2;

    invoke-direct {v0}, Lfx/kotlin/compose/ComposableSingletons$LambdasKt$2;-><init>()V

    const v1, -0x538460a0

    invoke-static {v1, v2, v0}, Landroidx/compose/runtime/internal/ComposableLambdaKt;->composableLambdaInstance(IZLjava/lang/Object;)Landroidx/compose/runtime/internal/ComposableLambda;

    move-result-object v0

    check-cast v0, Lkotlin/jvm/functions/Function2;

    sput-object v0, Lfx/kotlin/compose/ComposableSingletons$LambdasKt;->lambda$-1401184416:Lkotlin/jvm/functions/Function2;

    return-void
.end method

.method public constructor <init>()V
    .registers 1

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method static final lambda__1401184416$lambda$0(Landroidx/compose/runtime/Composer;I)Lkotlin/Unit;
    .registers 6
    .param p0, "$composer"    # Landroidx/compose/runtime/Composer;
    .param p1, "$changed"    # I

    and-int/lit8 v0, p1, 0x3

    const/4 v1, 0x2

    if-ne v0, v1, :cond_1

    invoke-interface {p0}, Landroidx/compose/runtime/Composer;->getSkipping()Z

    move-result v0

    if-nez v0, :cond_0

    goto :goto_0

    .line 37
    :cond_0
    invoke-interface {p0}, Landroidx/compose/runtime/Composer;->skipToGroupEnd()V

    goto :goto_1

    .line 0
    :cond_1
    :goto_0
    invoke-static {}, Landroidx/compose/runtime/ComposerKt;->isTraceInProgress()Z

    move-result v0

    if-eqz v0, :cond_2

    const/4 v0, -0x1

    const-string v2, "fx.kotlin.compose.ComposableSingletons$LambdasKt.lambda$-1401184416.<anonymous> (Lambdas.kt:37)"

    const v3, -0x538460a0

    invoke-static {v3, p1, v0, v2}, Landroidx/compose/runtime/ComposerKt;->traceEventStart(IIILjava/lang/String;)V

    .line 38
    :cond_2
    new-instance v0, Lfx/kotlin/compose/Theme;

    const-string v2, "light"

    invoke-direct {v0, v2, v1}, Lfx/kotlin/compose/Theme;-><init>(Ljava/lang/String;I)V

    new-instance v1, Lfx/kotlin/compose/Item;

    const/16 v2, 0x9

    const-string v3, "nine"

    invoke-direct {v1, v2, v3}, Lfx/kotlin/compose/Item;-><init>(ILjava/lang/String;)V

    invoke-static {v1}, Lkotlin/collections/CollectionsKt;->listOf(Ljava/lang/Object;)Ljava/util/List;

    move-result-object v1

    sget v2, Lfx/kotlin/compose/Theme;->$stable:I

    sget v3, Lfx/kotlin/compose/Item;->$stable:I

    shl-int/lit8 v3, v3, 0x3

    or-int/2addr v2, v3

    invoke-static {v0, v1, p0, v2}, Lfx/kotlin/compose/ComposeKt;->App(Lfx/kotlin/compose/Theme;Ljava/util/List;Landroidx/compose/runtime/Composer;I)V

    invoke-static {}, Landroidx/compose/runtime/ComposerKt;->isTraceInProgress()Z

    move-result v0

    if-eqz v0, :cond_3

    invoke-static {}, Landroidx/compose/runtime/ComposerKt;->traceEventEnd()V

    .line 39
    :cond_3
    :goto_1
    sget-object v0, Lkotlin/Unit;->INSTANCE:Lkotlin/Unit;

    return-object v0
.end method

.method static final lambda__335625733$lambda$0(Landroidx/compose/runtime/Composer;I)Lkotlin/Unit;
    .registers 5
    .param p0, "$composer"    # Landroidx/compose/runtime/Composer;
    .param p1, "$changed"    # I

    and-int/lit8 v0, p1, 0x3

    const/4 v1, 0x2

    if-ne v0, v1, :cond_1

    invoke-interface {p0}, Landroidx/compose/runtime/Composer;->getSkipping()Z

    move-result v0

    if-nez v0, :cond_0

    goto :goto_0

    .line 11
    :cond_0
    invoke-interface {p0}, Landroidx/compose/runtime/Composer;->skipToGroupEnd()V

    goto :goto_1

    .line 0
    :cond_1
    :goto_0
    invoke-static {}, Landroidx/compose/runtime/ComposerKt;->isTraceInProgress()Z

    move-result v0

    if-eqz v0, :cond_2

    const/4 v0, -0x1

    const-string v1, "fx.kotlin.compose.ComposableSingletons$LambdasKt.lambda$-335625733.<anonymous> (Lambdas.kt:11)"

    const v2, -0x14013e05

    invoke-static {v2, p1, v0, v1}, Landroidx/compose/runtime/ComposerKt;->traceEventStart(IIILjava/lang/String;)V

    .line 12
    :cond_2
    const-string v0, "first singleton"

    const/4 v1, 0x6

    invoke-static {v0, p0, v1}, Lfx/kotlin/compose/ComposeKt;->Text(Ljava/lang/String;Landroidx/compose/runtime/Composer;I)V

    invoke-static {}, Landroidx/compose/runtime/ComposerKt;->isTraceInProgress()Z

    move-result v0

    if-eqz v0, :cond_3

    invoke-static {}, Landroidx/compose/runtime/ComposerKt;->traceEventEnd()V

    .line 13
    :cond_3
    :goto_1
    sget-object v0, Lkotlin/Unit;->INSTANCE:Lkotlin/Unit;

    return-object v0
.end method

.method static final lambda__438549213$lambda$0(Landroidx/compose/runtime/Composer;I)Lkotlin/Unit;
    .registers 5
    .param p0, "$composer"    # Landroidx/compose/runtime/Composer;
    .param p1, "$changed"    # I

    and-int/lit8 v0, p1, 0x3

    const/4 v1, 0x2

    if-ne v0, v1, :cond_1

    invoke-interface {p0}, Landroidx/compose/runtime/Composer;->getSkipping()Z

    move-result v0

    if-nez v0, :cond_0

    goto :goto_0

    .line 19
    :cond_0
    invoke-interface {p0}, Landroidx/compose/runtime/Composer;->skipToGroupEnd()V

    goto :goto_1

    .line 0
    :cond_1
    :goto_0
    invoke-static {}, Landroidx/compose/runtime/ComposerKt;->isTraceInProgress()Z

    move-result v0

    if-eqz v0, :cond_2

    const/4 v0, -0x1

    const-string v1, "fx.kotlin.compose.ComposableSingletons$LambdasKt.lambda$-438549213.<anonymous> (Lambdas.kt:19)"

    const v2, -0x1a23badd

    invoke-static {v2, p1, v0, v1}, Landroidx/compose/runtime/ComposerKt;->traceEventStart(IIILjava/lang/String;)V

    .line 20
    :cond_2
    const-string v0, "second singleton"

    const/4 v1, 0x6

    invoke-static {v0, p0, v1}, Lfx/kotlin/compose/ComposeKt;->Text(Ljava/lang/String;Landroidx/compose/runtime/Composer;I)V

    invoke-static {}, Landroidx/compose/runtime/ComposerKt;->isTraceInProgress()Z

    move-result v0

    if-eqz v0, :cond_3

    invoke-static {}, Landroidx/compose/runtime/ComposerKt;->traceEventEnd()V

    .line 21
    :cond_3
    :goto_1
    sget-object v0, Lkotlin/Unit;->INSTANCE:Lkotlin/Unit;

    return-object v0
.end method


# virtual methods
.method public final getLambda$-1401184416$main()Lkotlin/jvm/functions/Function2;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Lkotlin/jvm/functions/Function2<",
            "Landroidx/compose/runtime/Composer;",
            "Ljava/lang/Integer;",
            "Lkotlin/Unit;",
            ">;"
        }
    .end annotation

    sget-object v0, Lfx/kotlin/compose/ComposableSingletons$LambdasKt;->lambda$-1401184416:Lkotlin/jvm/functions/Function2;

    return-object v0
.end method

.method public final getLambda$-335625733$main()Lkotlin/jvm/functions/Function2;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Lkotlin/jvm/functions/Function2<",
            "Landroidx/compose/runtime/Composer;",
            "Ljava/lang/Integer;",
            "Lkotlin/Unit;",
            ">;"
        }
    .end annotation

    sget-object v0, Lfx/kotlin/compose/ComposableSingletons$LambdasKt;->lambda$-335625733:Lkotlin/jvm/functions/Function2;

    return-object v0
.end method

.method public final getLambda$-438549213$main()Lkotlin/jvm/functions/Function2;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Lkotlin/jvm/functions/Function2<",
            "Landroidx/compose/runtime/Composer;",
            "Ljava/lang/Integer;",
            "Lkotlin/Unit;",
            ">;"
        }
    .end annotation

    sget-object v0, Lfx/kotlin/compose/ComposableSingletons$LambdasKt;->lambda$-438549213:Lkotlin/jvm/functions/Function2;

    return-object v0
.end method
