.class public final synthetic Lfx/kotlin/compose/ComposeKt$7;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Lkotlin/jvm/functions/Function2;


# instance fields
.field public final synthetic $r8$classId:B

.field public final synthetic f$0:Ljava/util/List;

.field public final synthetic f$1:I

.field public final synthetic f$2:I


# direct methods
.method public synthetic constructor <init>(Ljava/util/List;IIB)V
    .registers 5

    iput-byte p4, p0, Lfx/kotlin/compose/ComposeKt$7;->$r8$classId:B

    iput-object p1, p0, Lfx/kotlin/compose/ComposeKt$7;->f$0:Ljava/util/List;

    iput p2, p0, Lfx/kotlin/compose/ComposeKt$7;->f$1:I

    iput p3, p0, Lfx/kotlin/compose/ComposeKt$7;->f$2:I

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public final invoke(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 6

    iget-byte v0, p0, Lfx/kotlin/compose/ComposeKt$7;->$r8$classId:B

    iget v1, p0, Lfx/kotlin/compose/ComposeKt$7;->f$2:I

    iget v2, p0, Lfx/kotlin/compose/ComposeKt$7;->f$1:I

    iget-object p0, p0, Lfx/kotlin/compose/ComposeKt$7;->f$0:Ljava/util/List;

    check-cast p1, Landroidx/compose/runtime/Composer;

    check-cast p2, Ljava/lang/Integer;

    invoke-virtual {p2}, Ljava/lang/Integer;->intValue()I

    move-result p2

    packed-switch v0, :pswitch_data_0

    invoke-static {p0, v2, v1, p1, p2}, Lfx/kotlin/compose/ComposeKt;->$r8$lambda$GvqiVBXJhi4hGtwuwoeytJKtW7s(Ljava/util/List;IILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;

    move-result-object p0

    return-object p0

    :pswitch_0
    invoke-static {p0, v2, v1, p1, p2}, Lfx/kotlin/compose/ComposeKt;->$r8$lambda$rVCdioeJiLRb6FNp9Lwe7MeRnS8(Ljava/util/List;IILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;

    move-result-object p0

    return-object p0

    nop

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_0
    .end packed-switch
.end method
