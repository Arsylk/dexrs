.class public final synthetic Lfx/kotlin/compose/ComposeKt$10;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Lkotlin/jvm/functions/Function2;


# instance fields
.field public final synthetic $r8$classId:B

.field public final synthetic f$0:I

.field public final synthetic f$1:I


# direct methods
.method public synthetic constructor <init>(IIB)V
    .registers 4

    iput-byte p3, p0, Lfx/kotlin/compose/ComposeKt$10;->$r8$classId:B

    iput p1, p0, Lfx/kotlin/compose/ComposeKt$10;->f$0:I

    iput p2, p0, Lfx/kotlin/compose/ComposeKt$10;->f$1:I

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public final invoke(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 4

    iget-byte v0, p0, Lfx/kotlin/compose/ComposeKt$10;->$r8$classId:B

    check-cast p1, Landroidx/compose/runtime/Composer;

    check-cast p2, Ljava/lang/Integer;

    invoke-virtual {p2}, Ljava/lang/Integer;->intValue()I

    move-result p2

    packed-switch v0, :pswitch_data_0

    iget v0, p0, Lfx/kotlin/compose/ComposeKt$10;->f$0:I

    iget p0, p0, Lfx/kotlin/compose/ComposeKt$10;->f$1:I

    invoke-static {v0, p0, p1, p2}, Lfx/kotlin/compose/ComposeKt;->$r8$lambda$wSmqyxk8jPoeQ5cu-trPtrAPNko(IILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;

    move-result-object p0

    return-object p0

    :pswitch_0
    iget v0, p0, Lfx/kotlin/compose/ComposeKt$10;->f$0:I

    iget p0, p0, Lfx/kotlin/compose/ComposeKt$10;->f$1:I

    invoke-static {v0, p0, p1, p2}, Lfx/kotlin/compose/ComposeKt;->$r8$lambda$aY5xW36AMMnCvjUPDqElcZKgkCc(IILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;

    move-result-object p0

    return-object p0

    :pswitch_1
    iget v0, p0, Lfx/kotlin/compose/ComposeKt$10;->f$0:I

    iget p0, p0, Lfx/kotlin/compose/ComposeKt$10;->f$1:I

    invoke-static {v0, p0, p1, p2}, Lfx/kotlin/compose/ComposeKt;->$r8$lambda$GzZCq0YbEs-VhKqWtQbp6dwEMDg(IILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;

    move-result-object p0

    return-object p0

    :pswitch_2
    iget v0, p0, Lfx/kotlin/compose/ComposeKt$10;->f$0:I

    iget p0, p0, Lfx/kotlin/compose/ComposeKt$10;->f$1:I

    invoke-static {v0, p0, p1, p2}, Lfx/kotlin/compose/ComposeKt;->$r8$lambda$fcp0n7zm7ICwpoxXZWj4N_qnddQ(IILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;

    move-result-object p0

    return-object p0

    nop

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method
