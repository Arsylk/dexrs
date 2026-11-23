.class public final synthetic Lfx/kotlin/compose/ComposableSingletons$ComposeKt$0;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Lkotlin/jvm/functions/Function3;


# virtual methods
.method public final invoke(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 4

    check-cast p1, Lfx/kotlin/compose/Item;

    check-cast p2, Landroidx/compose/runtime/Composer;

    check-cast p3, Ljava/lang/Integer;

    invoke-virtual {p3}, Ljava/lang/Integer;->intValue()I

    move-result p0

    invoke-static {p1, p2, p0}, Lfx/kotlin/compose/ComposableSingletons$ComposeKt;->$r8$lambda$xUbAZQkhpPdH0ocQqR3YnTSqP6o(Lfx/kotlin/compose/Item;Landroidx/compose/runtime/Composer;I)Lkotlin/Unit;

    move-result-object p0

    return-object p0
.end method
