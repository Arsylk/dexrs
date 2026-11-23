.class public final synthetic Lfx/kotlin/compose/ComposeKt$20;
.super Ljava/lang/Object;
.source "D8$$SyntheticClass"

# interfaces
.implements Lkotlin/jvm/functions/Function2;


# annotations
.annotation runtime Lcom/android/tools/r8/annotations/LambdaMethod;
    holder = "Lfx/kotlin/compose/ComposeKt;"
    method = "Twelve$lambda$1"
    proto = "(IIIIIIIIIIIIIILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;"
.end annotation


# instance fields
.field public final synthetic f$0:I

.field public final synthetic f$1:I

.field public final synthetic f$10:I

.field public final synthetic f$11:I

.field public final synthetic f$12:I

.field public final synthetic f$13:I

.field public final synthetic f$2:I

.field public final synthetic f$3:I

.field public final synthetic f$4:I

.field public final synthetic f$5:I

.field public final synthetic f$6:I

.field public final synthetic f$7:I

.field public final synthetic f$8:I

.field public final synthetic f$9:I


# direct methods
.method public synthetic constructor <init>(IIIIIIIIIIIIII)V
    .registers 15

    .line 0
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput p1, p0, Lfx/kotlin/compose/ComposeKt$20;->f$0:I

    iput p2, p0, Lfx/kotlin/compose/ComposeKt$20;->f$1:I

    iput p3, p0, Lfx/kotlin/compose/ComposeKt$20;->f$2:I

    iput p4, p0, Lfx/kotlin/compose/ComposeKt$20;->f$3:I

    iput p5, p0, Lfx/kotlin/compose/ComposeKt$20;->f$4:I

    iput p6, p0, Lfx/kotlin/compose/ComposeKt$20;->f$5:I

    iput p7, p0, Lfx/kotlin/compose/ComposeKt$20;->f$6:I

    iput p8, p0, Lfx/kotlin/compose/ComposeKt$20;->f$7:I

    iput p9, p0, Lfx/kotlin/compose/ComposeKt$20;->f$8:I

    iput p10, p0, Lfx/kotlin/compose/ComposeKt$20;->f$9:I

    iput p11, p0, Lfx/kotlin/compose/ComposeKt$20;->f$10:I

    iput p12, p0, Lfx/kotlin/compose/ComposeKt$20;->f$11:I

    iput p13, p0, Lfx/kotlin/compose/ComposeKt$20;->f$12:I

    iput p14, p0, Lfx/kotlin/compose/ComposeKt$20;->f$13:I

    return-void
.end method


# virtual methods
.method public final invoke(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 20

    .line 0
    move-object/from16 v0, p0

    iget v1, v0, Lfx/kotlin/compose/ComposeKt$20;->f$0:I

    iget v2, v0, Lfx/kotlin/compose/ComposeKt$20;->f$1:I

    iget v3, v0, Lfx/kotlin/compose/ComposeKt$20;->f$2:I

    iget v4, v0, Lfx/kotlin/compose/ComposeKt$20;->f$3:I

    iget v5, v0, Lfx/kotlin/compose/ComposeKt$20;->f$4:I

    iget v6, v0, Lfx/kotlin/compose/ComposeKt$20;->f$5:I

    iget v7, v0, Lfx/kotlin/compose/ComposeKt$20;->f$6:I

    iget v8, v0, Lfx/kotlin/compose/ComposeKt$20;->f$7:I

    iget v9, v0, Lfx/kotlin/compose/ComposeKt$20;->f$8:I

    iget v10, v0, Lfx/kotlin/compose/ComposeKt$20;->f$9:I

    iget v11, v0, Lfx/kotlin/compose/ComposeKt$20;->f$10:I

    iget v12, v0, Lfx/kotlin/compose/ComposeKt$20;->f$11:I

    iget v13, v0, Lfx/kotlin/compose/ComposeKt$20;->f$12:I

    iget v14, v0, Lfx/kotlin/compose/ComposeKt$20;->f$13:I

    move-object/from16 v15, p1

    check-cast v15, Landroidx/compose/runtime/Composer;

    move-object/from16 v16, p2

    check-cast v16, Ljava/lang/Integer;

    invoke-virtual/range {v16 .. v16}, Ljava/lang/Integer;->intValue()I

    move-result v16

    invoke-static/range {v1 .. v16}, Lfx/kotlin/compose/ComposeKt;->Twelve$lambda$1(IIIIIIIIIIIIIILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;

    move-result-object v1

    return-object v1
.end method
