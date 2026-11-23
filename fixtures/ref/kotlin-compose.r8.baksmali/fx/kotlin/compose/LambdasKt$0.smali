.class public final synthetic Lfx/kotlin/compose/LambdasKt$0;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Lkotlin/jvm/functions/Function2;


# instance fields
.field public final synthetic $r8$classId:B

.field public final synthetic f$0:I


# direct methods
.method public synthetic constructor <init>(IB)V
    .registers 3

    iput-byte p2, p0, Lfx/kotlin/compose/LambdasKt$0;->$r8$classId:B

    iput p1, p0, Lfx/kotlin/compose/LambdasKt$0;->f$0:I

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public final invoke(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 4

    iget-byte v0, p0, Lfx/kotlin/compose/LambdasKt$0;->$r8$classId:B

    check-cast p1, Landroidx/compose/runtime/Composer;

    check-cast p2, Ljava/lang/Integer;

    invoke-virtual {p2}, Ljava/lang/Integer;->intValue()I

    move-result p2

    iget p0, p0, Lfx/kotlin/compose/LambdasKt$0;->f$0:I

    packed-switch v0, :pswitch_data_0

    invoke-static {p0, p1, p2}, Lfx/kotlin/compose/LambdasKt;->$r8$lambda$YBSB539oM4oLsrh2bbpfLWhZCTQ(ILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;

    move-result-object p0

    return-object p0

    :pswitch_0
    invoke-static {p0, p1, p2}, Lfx/kotlin/compose/ComposeKt;->$r8$lambda$IU1zZXnXe18OdfEkufHqz5g2TZ4(ILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;

    move-result-object p0

    return-object p0

    :pswitch_1
    invoke-static {p0, p1, p2}, Lfx/kotlin/compose/ComposeKt;->$r8$lambda$anPYq6wp6MtFAk37Yqj7ga6RLug(ILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;

    move-result-object p0

    return-object p0

    :pswitch_2
    invoke-static {p0, p1, p2}, Lfx/kotlin/compose/LambdasKt;->$r8$lambda$EWSKY-LH_aOy6ijAKP5Lr0mlPr4(ILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;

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
