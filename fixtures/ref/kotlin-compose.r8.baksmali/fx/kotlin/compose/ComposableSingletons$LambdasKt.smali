.class public final Lfx/kotlin/compose/ComposableSingletons$LambdasKt;
.super Ljava/lang/Object;
.source "SourceFile"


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
.method public static synthetic $r8$lambda$0j-UKCcCouIk7XwK1nxAeZIAMjA(Landroidx/compose/runtime/Composer;I)Lkotlin/Unit;
    .registers 2

    invoke-static {p0, p1}, Lfx/kotlin/compose/ComposableSingletons$LambdasKt;->lambda__335625733$lambda$0(Landroidx/compose/runtime/Composer;I)Lkotlin/Unit;

    move-result-object p0

    return-object p0
.end method

.method public static synthetic $r8$lambda$WgDAtL-lIWsP9VT8XJhnrINnZ4s(Landroidx/compose/runtime/Composer;I)Lkotlin/Unit;
    .registers 2

    invoke-static {p0, p1}, Lfx/kotlin/compose/ComposableSingletons$LambdasKt;->lambda__1401184416$lambda$0(Landroidx/compose/runtime/Composer;I)Lkotlin/Unit;

    move-result-object p0

    return-object p0
.end method

.method public static synthetic $r8$lambda$X7zPqodjUFKlgEkUJX7xL9_MTTs(Landroidx/compose/runtime/Composer;I)Lkotlin/Unit;
    .registers 2

    invoke-static {p0, p1}, Lfx/kotlin/compose/ComposableSingletons$LambdasKt;->lambda__438549213$lambda$0(Landroidx/compose/runtime/Composer;I)Lkotlin/Unit;

    move-result-object p0

    return-object p0
.end method

.method static constructor <clinit>()V
    .registers 3

    new-instance v0, Lfx/kotlin/compose/ComposableSingletons$LambdasKt;

    invoke-direct {v0}, Lfx/kotlin/compose/ComposableSingletons$LambdasKt;-><init>()V

    sput-object v0, Lfx/kotlin/compose/ComposableSingletons$LambdasKt;->INSTANCE:Lfx/kotlin/compose/ComposableSingletons$LambdasKt;

    .line 11
    new-instance v0, Lfx/kotlin/compose/ComposableSingletons$RunKt$0;

    const/4 v1, 0x1

    invoke-direct {v0, v1}, Lfx/kotlin/compose/ComposableSingletons$RunKt$0;-><init>(B)V

    const v1, -0x14013e05

    const/4 v2, 0x0

    invoke-static {v1, v2, v0}, Landroidx/compose/runtime/internal/ComposableLambdaKt;->composableLambdaInstance(IZLjava/lang/Object;)Landroidx/compose/runtime/internal/ComposableLambda;

    move-result-object v0

    sput-object v0, Lfx/kotlin/compose/ComposableSingletons$LambdasKt;->lambda$-335625733:Lkotlin/jvm/functions/Function2;

    .line 19
    new-instance v0, Lfx/kotlin/compose/ComposableSingletons$RunKt$0;

    const/4 v1, 0x2

    invoke-direct {v0, v1}, Lfx/kotlin/compose/ComposableSingletons$RunKt$0;-><init>(B)V

    const v1, -0x1a23badd

    invoke-static {v1, v2, v0}, Landroidx/compose/runtime/internal/ComposableLambdaKt;->composableLambdaInstance(IZLjava/lang/Object;)Landroidx/compose/runtime/internal/ComposableLambda;

    move-result-object v0

    sput-object v0, Lfx/kotlin/compose/ComposableSingletons$LambdasKt;->lambda$-438549213:Lkotlin/jvm/functions/Function2;

    .line 37
    new-instance v0, Lfx/kotlin/compose/ComposableSingletons$RunKt$0;

    const/4 v1, 0x3

    invoke-direct {v0, v1}, Lfx/kotlin/compose/ComposableSingletons$RunKt$0;-><init>(B)V

    const v1, -0x538460a0

    invoke-static {v1, v2, v0}, Landroidx/compose/runtime/internal/ComposableLambdaKt;->composableLambdaInstance(IZLjava/lang/Object;)Landroidx/compose/runtime/internal/ComposableLambda;

    move-result-object v0

    sput-object v0, Lfx/kotlin/compose/ComposableSingletons$LambdasKt;->lambda$-1401184416:Lkotlin/jvm/functions/Function2;

    return-void
.end method

.method public constructor <init>()V
    .registers 1

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method private static final lambda__1401184416$lambda$0(Landroidx/compose/runtime/Composer;I)Lkotlin/Unit;
    .registers 6

    and-int/lit8 v0, p1, 0x3

    const/4 v1, 0x2

    if-ne v0, v1, :cond_0

    invoke-interface {p0}, Landroidx/compose/runtime/Composer;->getSkipping()Z

    move-result v0

    if-eqz v0, :cond_0

    .line 37
    invoke-interface {p0}, Landroidx/compose/runtime/Composer;->skipToGroupEnd()V

    goto :goto_0

    .line 0
    :cond_0
    invoke-static {}, Landroidx/compose/runtime/ComposerKt;->isTraceInProgress()Z

    move-result v0

    if-eqz v0, :cond_1

    const/4 v0, -0x1

    const-string v2, "fx.kotlin.compose.ComposableSingletons$LambdasKt.lambda$-1401184416.<anonymous> (Lambdas.kt:37)"

    const v3, -0x538460a0

    invoke-static {v3, p1, v0, v2}, Landroidx/compose/runtime/ComposerKt;->traceEventStart(IIILjava/lang/String;)V

    .line 38
    :cond_1
    new-instance p1, Lfx/kotlin/compose/Theme;

    const-string v0, "light"

    invoke-direct {p1, v0, v1}, Lfx/kotlin/compose/Theme;-><init>(Ljava/lang/String;I)V

    new-instance v0, Lfx/kotlin/compose/Item;

    const/16 v1, 0x9

    const-string v2, "nine"

    invoke-direct {v0, v1, v2}, Lfx/kotlin/compose/Item;-><init>(ILjava/lang/String;)V

    invoke-static {v0}, Lkotlin/collections/CollectionsKt;->listOf(Ljava/lang/Object;)Ljava/util/List;

    move-result-object v0

    sget v1, Lfx/kotlin/compose/Theme;->$stable:I

    sget v2, Lfx/kotlin/compose/Item;->$stable:I

    shl-int/lit8 v2, v2, 0x3

    or-int/2addr v1, v2

    invoke-static {p1, v0, p0, v1}, Lfx/kotlin/compose/ComposeKt;->App(Lfx/kotlin/compose/Theme;Ljava/util/List;Landroidx/compose/runtime/Composer;I)V

    invoke-static {}, Landroidx/compose/runtime/ComposerKt;->isTraceInProgress()Z

    move-result p0

    if-eqz p0, :cond_2

    invoke-static {}, Landroidx/compose/runtime/ComposerKt;->traceEventEnd()V

    .line 39
    :cond_2
    :goto_0
    sget-object p0, Lkotlin/Unit;->INSTANCE:Lkotlin/Unit;

    return-object p0
.end method

.method private static final lambda__335625733$lambda$0(Landroidx/compose/runtime/Composer;I)Lkotlin/Unit;
    .registers 5

    and-int/lit8 v0, p1, 0x3

    const/4 v1, 0x2

    if-ne v0, v1, :cond_0

    invoke-interface {p0}, Landroidx/compose/runtime/Composer;->getSkipping()Z

    move-result v0

    if-eqz v0, :cond_0

    .line 11
    invoke-interface {p0}, Landroidx/compose/runtime/Composer;->skipToGroupEnd()V

    goto :goto_0

    .line 0
    :cond_0
    invoke-static {}, Landroidx/compose/runtime/ComposerKt;->isTraceInProgress()Z

    move-result v0

    if-eqz v0, :cond_1

    const/4 v0, -0x1

    const-string v1, "fx.kotlin.compose.ComposableSingletons$LambdasKt.lambda$-335625733.<anonymous> (Lambdas.kt:11)"

    const v2, -0x14013e05

    invoke-static {v2, p1, v0, v1}, Landroidx/compose/runtime/ComposerKt;->traceEventStart(IIILjava/lang/String;)V

    .line 12
    :cond_1
    const-string p1, "first singleton"

    const/4 v0, 0x6

    invoke-static {p1, p0, v0}, Lfx/kotlin/compose/ComposeKt;->Text(Ljava/lang/String;Landroidx/compose/runtime/Composer;I)V

    invoke-static {}, Landroidx/compose/runtime/ComposerKt;->isTraceInProgress()Z

    move-result p0

    if-eqz p0, :cond_2

    invoke-static {}, Landroidx/compose/runtime/ComposerKt;->traceEventEnd()V

    .line 13
    :cond_2
    :goto_0
    sget-object p0, Lkotlin/Unit;->INSTANCE:Lkotlin/Unit;

    return-object p0
.end method

.method private static final lambda__438549213$lambda$0(Landroidx/compose/runtime/Composer;I)Lkotlin/Unit;
    .registers 5

    and-int/lit8 v0, p1, 0x3

    const/4 v1, 0x2

    if-ne v0, v1, :cond_0

    invoke-interface {p0}, Landroidx/compose/runtime/Composer;->getSkipping()Z

    move-result v0

    if-eqz v0, :cond_0

    .line 19
    invoke-interface {p0}, Landroidx/compose/runtime/Composer;->skipToGroupEnd()V

    goto :goto_0

    .line 0
    :cond_0
    invoke-static {}, Landroidx/compose/runtime/ComposerKt;->isTraceInProgress()Z

    move-result v0

    if-eqz v0, :cond_1

    const/4 v0, -0x1

    const-string v1, "fx.kotlin.compose.ComposableSingletons$LambdasKt.lambda$-438549213.<anonymous> (Lambdas.kt:19)"

    const v2, -0x1a23badd

    invoke-static {v2, p1, v0, v1}, Landroidx/compose/runtime/ComposerKt;->traceEventStart(IIILjava/lang/String;)V

    .line 20
    :cond_1
    const-string p1, "second singleton"

    const/4 v0, 0x6

    invoke-static {p1, p0, v0}, Lfx/kotlin/compose/ComposeKt;->Text(Ljava/lang/String;Landroidx/compose/runtime/Composer;I)V

    invoke-static {}, Landroidx/compose/runtime/ComposerKt;->isTraceInProgress()Z

    move-result p0

    if-eqz p0, :cond_2

    invoke-static {}, Landroidx/compose/runtime/ComposerKt;->traceEventEnd()V

    .line 21
    :cond_2
    :goto_0
    sget-object p0, Lkotlin/Unit;->INSTANCE:Lkotlin/Unit;

    return-object p0
.end method


# virtual methods
.method public final getLambda$-1401184416$main()Lkotlin/jvm/functions/Function2;
    .registers 1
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

    sget-object p0, Lfx/kotlin/compose/ComposableSingletons$LambdasKt;->lambda$-1401184416:Lkotlin/jvm/functions/Function2;

    return-object p0
.end method

.method public final getLambda$-335625733$main()Lkotlin/jvm/functions/Function2;
    .registers 1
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

    sget-object p0, Lfx/kotlin/compose/ComposableSingletons$LambdasKt;->lambda$-335625733:Lkotlin/jvm/functions/Function2;

    return-object p0
.end method

.method public final getLambda$-438549213$main()Lkotlin/jvm/functions/Function2;
    .registers 1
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

    sget-object p0, Lfx/kotlin/compose/ComposableSingletons$LambdasKt;->lambda$-438549213:Lkotlin/jvm/functions/Function2;

    return-object p0
.end method
