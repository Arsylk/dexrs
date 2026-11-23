.class public final synthetic Lfx/kotlin/compose/ComposeKt$5;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Lkotlin/jvm/functions/Function2;


# instance fields
.field public final synthetic f$0:I

.field public final synthetic f$1:I

.field public final synthetic f$2:I


# direct methods
.method public synthetic constructor <init>(III)V
    .registers 4

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput p1, p0, Lfx/kotlin/compose/ComposeKt$5;->f$0:I

    iput p2, p0, Lfx/kotlin/compose/ComposeKt$5;->f$1:I

    iput p3, p0, Lfx/kotlin/compose/ComposeKt$5;->f$2:I

    return-void
.end method


# virtual methods
.method public final invoke(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 5

    check-cast p1, Landroidx/compose/runtime/Composer;

    check-cast p2, Ljava/lang/Integer;

    invoke-virtual {p2}, Ljava/lang/Integer;->intValue()I

    move-result p2

    iget v0, p0, Lfx/kotlin/compose/ComposeKt$5;->f$0:I

    iget v1, p0, Lfx/kotlin/compose/ComposeKt$5;->f$1:I

    iget p0, p0, Lfx/kotlin/compose/ComposeKt$5;->f$2:I

    invoke-static {v0, v1, p0, p1, p2}, Lfx/kotlin/compose/ComposeKt;->$r8$lambda$Mf9TnDj8TWdBCvgOSo6l_HTX5yw(IIILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;

    move-result-object p0

    return-object p0
.end method
