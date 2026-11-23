.class public final synthetic Lfx/kotlin/compose/ComposeKt$5;
.super Ljava/lang/Object;
.source "D8$$SyntheticClass"

# interfaces
.implements Lkotlin/jvm/functions/Function2;


# annotations
.annotation runtime Lcom/android/tools/r8/annotations/LambdaMethod;
    holder = "Lfx/kotlin/compose/ComposeKt;"
    method = "Defaulted$lambda$1"
    proto = "(IIILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;"
.end annotation


# instance fields
.field public final synthetic f$0:I

.field public final synthetic f$1:I

.field public final synthetic f$2:I


# direct methods
.method public synthetic constructor <init>(III)V
    .registers 4

    .line 0
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput p1, p0, Lfx/kotlin/compose/ComposeKt$5;->f$0:I

    iput p2, p0, Lfx/kotlin/compose/ComposeKt$5;->f$1:I

    iput p3, p0, Lfx/kotlin/compose/ComposeKt$5;->f$2:I

    return-void
.end method


# virtual methods
.method public final invoke(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 6

    .line 0
    iget v0, p0, Lfx/kotlin/compose/ComposeKt$5;->f$0:I

    iget v1, p0, Lfx/kotlin/compose/ComposeKt$5;->f$1:I

    iget v2, p0, Lfx/kotlin/compose/ComposeKt$5;->f$2:I

    check-cast p1, Landroidx/compose/runtime/Composer;

    check-cast p2, Ljava/lang/Integer;

    invoke-virtual {p2}, Ljava/lang/Integer;->intValue()I

    move-result p2

    invoke-static {v0, v1, v2, p1, p2}, Lfx/kotlin/compose/ComposeKt;->Defaulted$lambda$1(IIILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;

    move-result-object p1

    return-object p1
.end method
