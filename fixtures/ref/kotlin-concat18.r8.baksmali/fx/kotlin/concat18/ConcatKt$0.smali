.class public final synthetic Lfx/kotlin/concat18/ConcatKt$0;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Lkotlin/jvm/functions/Function1;


# virtual methods
.method public final invoke(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 2

    check-cast p1, Ljava/lang/Integer;

    invoke-virtual {p1}, Ljava/lang/Integer;->intValue()I

    move-result p0

    invoke-static {p0}, Lfx/kotlin/concat18/ConcatKt;->$r8$lambda$SJeWrHvgQtM7E8VnhtGG-jgmziU(I)Ljava/lang/CharSequence;

    move-result-object p0

    return-object p0
.end method
