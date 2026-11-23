.class public final synthetic Lfx/kotlin/compose/ComposeKt$15;
.super Ljava/lang/Object;
.source "D8$$SyntheticClass"

# interfaces
.implements Lkotlin/jvm/functions/Function2;


# annotations
.annotation runtime Lcom/android/tools/r8/annotations/LambdaMethod;
    holder = "Lfx/kotlin/compose/ComposeKt;"
    method = "Label$lambda$0"
    proto = "(Ljava/lang/String;ILjava/lang/String;IILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;"
.end annotation


# instance fields
.field public final synthetic f$0:Ljava/lang/String;

.field public final synthetic f$1:I

.field public final synthetic f$2:Ljava/lang/String;

.field public final synthetic f$3:I

.field public final synthetic f$4:I


# direct methods
.method public synthetic constructor <init>(Ljava/lang/String;ILjava/lang/String;II)V
    .registers 6

    .line 0
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput-object p1, p0, Lfx/kotlin/compose/ComposeKt$15;->f$0:Ljava/lang/String;

    iput p2, p0, Lfx/kotlin/compose/ComposeKt$15;->f$1:I

    iput-object p3, p0, Lfx/kotlin/compose/ComposeKt$15;->f$2:Ljava/lang/String;

    iput p4, p0, Lfx/kotlin/compose/ComposeKt$15;->f$3:I

    iput p5, p0, Lfx/kotlin/compose/ComposeKt$15;->f$4:I

    return-void
.end method


# virtual methods
.method public final invoke(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 10

    .line 0
    iget-object v0, p0, Lfx/kotlin/compose/ComposeKt$15;->f$0:Ljava/lang/String;

    iget v1, p0, Lfx/kotlin/compose/ComposeKt$15;->f$1:I

    iget-object v2, p0, Lfx/kotlin/compose/ComposeKt$15;->f$2:Ljava/lang/String;

    iget v3, p0, Lfx/kotlin/compose/ComposeKt$15;->f$3:I

    iget v4, p0, Lfx/kotlin/compose/ComposeKt$15;->f$4:I

    move-object v5, p1

    check-cast v5, Landroidx/compose/runtime/Composer;

    check-cast p2, Ljava/lang/Integer;

    invoke-virtual {p2}, Ljava/lang/Integer;->intValue()I

    move-result v6

    invoke-static/range {v0 .. v6}, Lfx/kotlin/compose/ComposeKt;->Label$lambda$0(Ljava/lang/String;ILjava/lang/String;IILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;

    move-result-object p1

    return-object p1
.end method
