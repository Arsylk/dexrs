.class public final synthetic Lfx/kotlin/compose/ComposeKt$3;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Lkotlin/jvm/functions/Function2;


# instance fields
.field public final synthetic $r8$classId:B

.field public final synthetic f$0:Ljava/lang/Object;

.field public final synthetic f$1:Ljava/lang/Object;

.field public final synthetic f$2:I


# direct methods
.method public synthetic constructor <init>(Ljava/lang/Object;Ljava/lang/Object;IB)V
    .registers 5

    iput-byte p4, p0, Lfx/kotlin/compose/ComposeKt$3;->$r8$classId:B

    iput-object p1, p0, Lfx/kotlin/compose/ComposeKt$3;->f$0:Ljava/lang/Object;

    iput-object p2, p0, Lfx/kotlin/compose/ComposeKt$3;->f$1:Ljava/lang/Object;

    iput p3, p0, Lfx/kotlin/compose/ComposeKt$3;->f$2:I

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public synthetic constructor <init>(Ljava/util/List;Lkotlin/jvm/functions/Function3;I)V
    .registers 5

    const/4 v0, 0x2

    iput-byte v0, p0, Lfx/kotlin/compose/ComposeKt$3;->$r8$classId:B

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput-object p1, p0, Lfx/kotlin/compose/ComposeKt$3;->f$1:Ljava/lang/Object;

    iput-object p2, p0, Lfx/kotlin/compose/ComposeKt$3;->f$0:Ljava/lang/Object;

    iput p3, p0, Lfx/kotlin/compose/ComposeKt$3;->f$2:I

    return-void
.end method


# virtual methods
.method public final invoke(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 5

    iget-byte v0, p0, Lfx/kotlin/compose/ComposeKt$3;->$r8$classId:B

    packed-switch v0, :pswitch_data_0

    iget-object v0, p0, Lfx/kotlin/compose/ComposeKt$3;->f$1:Ljava/lang/Object;

    check-cast v0, Ljava/util/List;

    iget-object v1, p0, Lfx/kotlin/compose/ComposeKt$3;->f$0:Ljava/lang/Object;

    check-cast v1, Lkotlin/jvm/functions/Function3;

    check-cast p1, Landroidx/compose/runtime/Composer;

    check-cast p2, Ljava/lang/Integer;

    invoke-virtual {p2}, Ljava/lang/Integer;->intValue()I

    move-result p2

    iget p0, p0, Lfx/kotlin/compose/ComposeKt$3;->f$2:I

    invoke-static {v0, v1, p0, p1, p2}, Lfx/kotlin/compose/ComposeKt;->$r8$lambda$CcxbIPejiwVam51DB5itsZJ3eds(Ljava/util/List;Lkotlin/jvm/functions/Function3;ILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;

    move-result-object p0

    return-object p0

    :pswitch_0
    iget-object v0, p0, Lfx/kotlin/compose/ComposeKt$3;->f$0:Ljava/lang/Object;

    check-cast v0, Ljava/lang/String;

    iget-object v1, p0, Lfx/kotlin/compose/ComposeKt$3;->f$1:Ljava/lang/Object;

    check-cast v1, Lkotlin/jvm/functions/Function2;

    check-cast p1, Landroidx/compose/runtime/Composer;

    check-cast p2, Ljava/lang/Integer;

    invoke-virtual {p2}, Ljava/lang/Integer;->intValue()I

    move-result p2

    iget p0, p0, Lfx/kotlin/compose/ComposeKt$3;->f$2:I

    invoke-static {v0, v1, p0, p1, p2}, Lfx/kotlin/compose/ComposeKt;->$r8$lambda$h3dW-gLtrdCWOKbRnnDLbha344Y(Ljava/lang/String;Lkotlin/jvm/functions/Function2;ILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;

    move-result-object p0

    return-object p0

    :pswitch_1
    iget-object v0, p0, Lfx/kotlin/compose/ComposeKt$3;->f$0:Ljava/lang/Object;

    check-cast v0, Lfx/kotlin/compose/Theme;

    iget-object v1, p0, Lfx/kotlin/compose/ComposeKt$3;->f$1:Ljava/lang/Object;

    check-cast v1, Ljava/util/List;

    check-cast p1, Landroidx/compose/runtime/Composer;

    check-cast p2, Ljava/lang/Integer;

    invoke-virtual {p2}, Ljava/lang/Integer;->intValue()I

    move-result p2

    iget p0, p0, Lfx/kotlin/compose/ComposeKt$3;->f$2:I

    invoke-static {v0, v1, p0, p1, p2}, Lfx/kotlin/compose/ComposeKt;->$r8$lambda$9K87pb7TEv69WtdS2gV-ZqcfRVk(Lfx/kotlin/compose/Theme;Ljava/util/List;ILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;

    move-result-object p0

    return-object p0

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method
