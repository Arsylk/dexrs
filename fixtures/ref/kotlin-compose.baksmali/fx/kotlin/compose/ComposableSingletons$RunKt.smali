.class public final Lfx/kotlin/compose/ComposableSingletons$RunKt;
.super Ljava/lang/Object;
.source "Run.kt"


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
.field public static final INSTANCE:Lfx/kotlin/compose/ComposableSingletons$RunKt;

.field private static lambda$389457094:Lkotlin/jvm/functions/Function2;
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

    new-instance v0, Lfx/kotlin/compose/ComposableSingletons$RunKt;

    invoke-direct {v0}, Lfx/kotlin/compose/ComposableSingletons$RunKt;-><init>()V

    sput-object v0, Lfx/kotlin/compose/ComposableSingletons$RunKt;->INSTANCE:Lfx/kotlin/compose/ComposableSingletons$RunKt;

    .line 31
    new-instance v0, Lfx/kotlin/compose/ComposableSingletons$RunKt$0;

    invoke-direct {v0}, Lfx/kotlin/compose/ComposableSingletons$RunKt$0;-><init>()V

    const v1, 0x1736a4c6

    const/4 v2, 0x0

    invoke-static {v1, v2, v0}, Landroidx/compose/runtime/internal/ComposableLambdaKt;->composableLambdaInstance(IZLjava/lang/Object;)Landroidx/compose/runtime/internal/ComposableLambda;

    move-result-object v0

    check-cast v0, Lkotlin/jvm/functions/Function2;

    sput-object v0, Lfx/kotlin/compose/ComposableSingletons$RunKt;->lambda$389457094:Lkotlin/jvm/functions/Function2;

    return-void
.end method

.method public constructor <init>()V
    .registers 1

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method static final lambda_389457094$lambda$0(Landroidx/compose/runtime/Composer;I)Lkotlin/Unit;
    .registers 9
    .param p0, "$composer"    # Landroidx/compose/runtime/Composer;
    .param p1, "$changed"    # I

    and-int/lit8 v0, p1, 0x3

    const/4 v1, 0x2

    if-ne v0, v1, :cond_1

    invoke-interface {p0}, Landroidx/compose/runtime/Composer;->getSkipping()Z

    move-result v0

    if-nez v0, :cond_0

    goto :goto_0

    .line 31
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

    const-string v2, "fx.kotlin.compose.ComposableSingletons$RunKt.lambda$389457094.<anonymous> (Run.kt:30)"

    const v3, 0x1736a4c6

    invoke-static {v3, p1, v0, v2}, Landroidx/compose/runtime/ComposerKt;->traceEventStart(IIILjava/lang/String;)V

    .line 31
    :cond_2
    new-instance v0, Lfx/kotlin/compose/Theme;

    const-string v2, "t"

    const/4 v3, 0x3

    invoke-direct {v0, v2, v3}, Lfx/kotlin/compose/Theme;-><init>(Ljava/lang/String;I)V

    new-array v2, v1, [Lfx/kotlin/compose/Item;

    new-instance v4, Lfx/kotlin/compose/Item;

    const-string v5, "one"

    const/4 v6, 0x1

    invoke-direct {v4, v6, v5}, Lfx/kotlin/compose/Item;-><init>(ILjava/lang/String;)V

    const/4 v5, 0x0

    aput-object v4, v2, v5

    new-instance v4, Lfx/kotlin/compose/Item;

    const-string v5, "two"

    invoke-direct {v4, v1, v5}, Lfx/kotlin/compose/Item;-><init>(ILjava/lang/String;)V

    aput-object v4, v2, v6

    invoke-static {v2}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v1

    sget v2, Lfx/kotlin/compose/Theme;->$stable:I

    sget v4, Lfx/kotlin/compose/Item;->$stable:I

    shl-int/lit8 v3, v4, 0x3

    or-int/2addr v2, v3

    invoke-static {v0, v1, p0, v2}, Lfx/kotlin/compose/ComposeKt;->App(Lfx/kotlin/compose/Theme;Ljava/util/List;Landroidx/compose/runtime/Composer;I)V

    invoke-static {}, Landroidx/compose/runtime/ComposerKt;->isTraceInProgress()Z

    move-result v0

    if-eqz v0, :cond_3

    invoke-static {}, Landroidx/compose/runtime/ComposerKt;->traceEventEnd()V

    :cond_3
    :goto_1
    sget-object v0, Lkotlin/Unit;->INSTANCE:Lkotlin/Unit;

    return-object v0
.end method


# virtual methods
.method public final getLambda$389457094$main()Lkotlin/jvm/functions/Function2;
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

    sget-object v0, Lfx/kotlin/compose/ComposableSingletons$RunKt;->lambda$389457094:Lkotlin/jvm/functions/Function2;

    return-object v0
.end method
