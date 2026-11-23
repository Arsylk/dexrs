.class public final Lfx/kotlin/compose/ComposableSingletons$RunKt;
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
.method public static synthetic $r8$lambda$P2-VN3ShEnGWb00cafJPLSe0TNA(Landroidx/compose/runtime/Composer;I)Lkotlin/Unit;
    .registers 2

    invoke-static {p0, p1}, Lfx/kotlin/compose/ComposableSingletons$RunKt;->lambda_389457094$lambda$0(Landroidx/compose/runtime/Composer;I)Lkotlin/Unit;

    move-result-object p0

    return-object p0
.end method

.method static constructor <clinit>()V
    .registers 3

    new-instance v0, Lfx/kotlin/compose/ComposableSingletons$RunKt;

    invoke-direct {v0}, Lfx/kotlin/compose/ComposableSingletons$RunKt;-><init>()V

    sput-object v0, Lfx/kotlin/compose/ComposableSingletons$RunKt;->INSTANCE:Lfx/kotlin/compose/ComposableSingletons$RunKt;

    .line 31
    new-instance v0, Lfx/kotlin/compose/ComposableSingletons$RunKt$0;

    const/4 v1, 0x0

    invoke-direct {v0, v1}, Lfx/kotlin/compose/ComposableSingletons$RunKt$0;-><init>(B)V

    const v1, 0x1736a4c6

    const/4 v2, 0x0

    invoke-static {v1, v2, v0}, Landroidx/compose/runtime/internal/ComposableLambdaKt;->composableLambdaInstance(IZLjava/lang/Object;)Landroidx/compose/runtime/internal/ComposableLambda;

    move-result-object v0

    sput-object v0, Lfx/kotlin/compose/ComposableSingletons$RunKt;->lambda$389457094:Lkotlin/jvm/functions/Function2;

    return-void
.end method

.method public constructor <init>()V
    .registers 1

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method private static final lambda_389457094$lambda$0(Landroidx/compose/runtime/Composer;I)Lkotlin/Unit;
    .registers 7

    and-int/lit8 v0, p1, 0x3

    const/4 v1, 0x2

    if-ne v0, v1, :cond_0

    invoke-interface {p0}, Landroidx/compose/runtime/Composer;->getSkipping()Z

    move-result v0

    if-eqz v0, :cond_0

    .line 31
    invoke-interface {p0}, Landroidx/compose/runtime/Composer;->skipToGroupEnd()V

    goto :goto_0

    .line 0
    :cond_0
    invoke-static {}, Landroidx/compose/runtime/ComposerKt;->isTraceInProgress()Z

    move-result v0

    if-eqz v0, :cond_1

    const/4 v0, -0x1

    const-string v2, "fx.kotlin.compose.ComposableSingletons$RunKt.lambda$389457094.<anonymous> (Run.kt:30)"

    const v3, 0x1736a4c6

    invoke-static {v3, p1, v0, v2}, Landroidx/compose/runtime/ComposerKt;->traceEventStart(IIILjava/lang/String;)V

    .line 31
    :cond_1
    new-instance p1, Lfx/kotlin/compose/Theme;

    const-string v0, "t"

    const/4 v2, 0x3

    invoke-direct {p1, v0, v2}, Lfx/kotlin/compose/Theme;-><init>(Ljava/lang/String;I)V

    new-instance v0, Lfx/kotlin/compose/Item;

    const/4 v3, 0x1

    const-string v4, "one"

    invoke-direct {v0, v3, v4}, Lfx/kotlin/compose/Item;-><init>(ILjava/lang/String;)V

    new-instance v3, Lfx/kotlin/compose/Item;

    const-string v4, "two"

    invoke-direct {v3, v1, v4}, Lfx/kotlin/compose/Item;-><init>(ILjava/lang/String;)V

    filled-new-array {v0, v3}, [Lfx/kotlin/compose/Item;

    move-result-object v0

    invoke-static {v0}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v0

    sget v1, Lfx/kotlin/compose/Theme;->$stable:I

    sget v3, Lfx/kotlin/compose/Item;->$stable:I

    shl-int/2addr v3, v2

    or-int/2addr v1, v3

    invoke-static {p1, v0, p0, v1}, Lfx/kotlin/compose/ComposeKt;->App(Lfx/kotlin/compose/Theme;Ljava/util/List;Landroidx/compose/runtime/Composer;I)V

    invoke-static {}, Landroidx/compose/runtime/ComposerKt;->isTraceInProgress()Z

    move-result p0

    if-eqz p0, :cond_2

    invoke-static {}, Landroidx/compose/runtime/ComposerKt;->traceEventEnd()V

    :cond_2
    :goto_0
    sget-object p0, Lkotlin/Unit;->INSTANCE:Lkotlin/Unit;

    return-object p0
.end method


# virtual methods
.method public final getLambda$389457094$main()Lkotlin/jvm/functions/Function2;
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

    sget-object p0, Lfx/kotlin/compose/ComposableSingletons$RunKt;->lambda$389457094:Lkotlin/jvm/functions/Function2;

    return-object p0
.end method
