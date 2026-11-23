.class public final Lfx/kotlin/compose/LambdasKt;
.super Ljava/lang/Object;
.source "SourceFile"


# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u000e\n\u0000\n\u0002\u0010\u0002\n\u0000\n\u0002\u0018\u0002\n\u0000\u001a\u0011\u0010\u0000\u001a\u00020\u0001H\u0007b\u0002\u0008\u0003\u00a2\u0006\u0002\u0010\u0002\u001a\u0011\u0010\u0004\u001a\u00020\u0001H\u0007b\u0002\u0008\u0003\u00a2\u0006\u0002\u0010\u0002"
    }
    d2 = {
        "Singletons",
        "",
        "(Landroidx/compose/runtime/Composer;I)V",
        "Landroidx/compose/runtime/Composable;",
        "Other"
    }
    k = 0x2
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# direct methods
.method public static synthetic $r8$lambda$EWSKY-LH_aOy6ijAKP5Lr0mlPr4(ILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;
    .registers 3

    invoke-static {p0, p1, p2}, Lfx/kotlin/compose/LambdasKt;->Other$lambda$0(ILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;

    move-result-object p0

    return-object p0
.end method

.method public static synthetic $r8$lambda$YBSB539oM4oLsrh2bbpfLWhZCTQ(ILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;
    .registers 3

    invoke-static {p0, p1, p2}, Lfx/kotlin/compose/LambdasKt;->Singletons$lambda$0(ILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;

    move-result-object p0

    return-object p0
.end method

.method public static final Other(Landroidx/compose/runtime/Composer;I)V
    .registers 5

    const v0, 0x397fe045

    .line 18
    invoke-interface {p0, v0}, Landroidx/compose/runtime/Composer;->startRestartGroup(I)Landroidx/compose/runtime/Composer;

    move-result-object p0

    if-nez p1, :cond_0

    invoke-interface {p0}, Landroidx/compose/runtime/Composer;->getSkipping()Z

    move-result v1

    if-eqz v1, :cond_0

    invoke-interface {p0}, Landroidx/compose/runtime/Composer;->skipToGroupEnd()V

    goto :goto_0

    :cond_0
    invoke-static {}, Landroidx/compose/runtime/ComposerKt;->isTraceInProgress()Z

    move-result v1

    if-eqz v1, :cond_1

    const/4 v1, -0x1

    const-string v2, "fx.kotlin.compose.Other (Lambdas.kt:17)"

    invoke-static {v0, p1, v1, v2}, Landroidx/compose/runtime/ComposerKt;->traceEventStart(IIILjava/lang/String;)V

    .line 19
    :cond_1
    sget-object v0, Lfx/kotlin/compose/ComposableSingletons$LambdasKt;->INSTANCE:Lfx/kotlin/compose/ComposableSingletons$LambdasKt;

    invoke-virtual {v0}, Lfx/kotlin/compose/ComposableSingletons$LambdasKt;->getLambda$-438549213$main()Lkotlin/jvm/functions/Function2;

    move-result-object v0

    const/16 v1, 0x36

    const-string v2, "two"

    invoke-static {v2, v0, p0, v1}, Lfx/kotlin/compose/ComposeKt;->Card(Ljava/lang/String;Lkotlin/jvm/functions/Function2;Landroidx/compose/runtime/Composer;I)V

    invoke-static {}, Landroidx/compose/runtime/ComposerKt;->isTraceInProgress()Z

    move-result v0

    if-eqz v0, :cond_2

    invoke-static {}, Landroidx/compose/runtime/ComposerKt;->traceEventEnd()V

    .line 22
    :cond_2
    :goto_0
    invoke-interface {p0}, Landroidx/compose/runtime/Composer;->endRestartGroup()Landroidx/compose/runtime/ScopeUpdateScope;

    move-result-object p0

    if-eqz p0, :cond_3

    new-instance v0, Lfx/kotlin/compose/LambdasKt$0;

    const/4 v1, 0x0

    invoke-direct {v0, p1, v1}, Lfx/kotlin/compose/LambdasKt$0;-><init>(IB)V

    invoke-interface {p0, v0}, Landroidx/compose/runtime/ScopeUpdateScope;->updateScope(Lkotlin/jvm/functions/Function2;)V

    :cond_3
    return-void
.end method

.method private static final Other$lambda$0(ILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;
    .registers 3

    or-int/lit8 p0, p0, 0x1

    invoke-static {p0}, Landroidx/compose/runtime/RecomposeScopeImplKt;->updateChangedFlags(I)I

    move-result p0

    invoke-static {p1, p0}, Lfx/kotlin/compose/LambdasKt;->Other(Landroidx/compose/runtime/Composer;I)V

    sget-object p0, Lkotlin/Unit;->INSTANCE:Lkotlin/Unit;

    return-object p0
.end method

.method public static final Singletons(Landroidx/compose/runtime/Composer;I)V
    .registers 5

    const v0, 0x1f68cc19

    .line 10
    invoke-interface {p0, v0}, Landroidx/compose/runtime/Composer;->startRestartGroup(I)Landroidx/compose/runtime/Composer;

    move-result-object p0

    if-nez p1, :cond_0

    invoke-interface {p0}, Landroidx/compose/runtime/Composer;->getSkipping()Z

    move-result v1

    if-eqz v1, :cond_0

    invoke-interface {p0}, Landroidx/compose/runtime/Composer;->skipToGroupEnd()V

    goto :goto_0

    :cond_0
    invoke-static {}, Landroidx/compose/runtime/ComposerKt;->isTraceInProgress()Z

    move-result v1

    if-eqz v1, :cond_1

    const/4 v1, -0x1

    const-string v2, "fx.kotlin.compose.Singletons (Lambdas.kt:9)"

    invoke-static {v0, p1, v1, v2}, Landroidx/compose/runtime/ComposerKt;->traceEventStart(IIILjava/lang/String;)V

    .line 11
    :cond_1
    sget-object v0, Lfx/kotlin/compose/ComposableSingletons$LambdasKt;->INSTANCE:Lfx/kotlin/compose/ComposableSingletons$LambdasKt;

    invoke-virtual {v0}, Lfx/kotlin/compose/ComposableSingletons$LambdasKt;->getLambda$-335625733$main()Lkotlin/jvm/functions/Function2;

    move-result-object v0

    const/16 v1, 0x36

    const-string v2, "one"

    invoke-static {v2, v0, p0, v1}, Lfx/kotlin/compose/ComposeKt;->Card(Ljava/lang/String;Lkotlin/jvm/functions/Function2;Landroidx/compose/runtime/Composer;I)V

    const/4 v0, 0x0

    .line 14
    invoke-static {p0, v0}, Lfx/kotlin/compose/LambdasKt;->Other(Landroidx/compose/runtime/Composer;I)V

    invoke-static {}, Landroidx/compose/runtime/ComposerKt;->isTraceInProgress()Z

    move-result v0

    if-eqz v0, :cond_2

    invoke-static {}, Landroidx/compose/runtime/ComposerKt;->traceEventEnd()V

    .line 15
    :cond_2
    :goto_0
    invoke-interface {p0}, Landroidx/compose/runtime/Composer;->endRestartGroup()Landroidx/compose/runtime/ScopeUpdateScope;

    move-result-object p0

    if-eqz p0, :cond_3

    new-instance v0, Lfx/kotlin/compose/LambdasKt$0;

    const/4 v1, 0x3

    invoke-direct {v0, p1, v1}, Lfx/kotlin/compose/LambdasKt$0;-><init>(IB)V

    invoke-interface {p0, v0}, Landroidx/compose/runtime/ScopeUpdateScope;->updateScope(Lkotlin/jvm/functions/Function2;)V

    :cond_3
    return-void
.end method

.method private static final Singletons$lambda$0(ILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;
    .registers 3

    or-int/lit8 p0, p0, 0x1

    invoke-static {p0}, Landroidx/compose/runtime/RecomposeScopeImplKt;->updateChangedFlags(I)I

    move-result p0

    invoke-static {p1, p0}, Lfx/kotlin/compose/LambdasKt;->Singletons(Landroidx/compose/runtime/Composer;I)V

    sget-object p0, Lkotlin/Unit;->INSTANCE:Lkotlin/Unit;

    return-object p0
.end method
