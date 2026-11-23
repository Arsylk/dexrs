.class public final synthetic Lfx/kotlin/compose/ComposeKt$0;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Lkotlin/jvm/functions/Function2;


# instance fields
.field public final synthetic $r8$classId:B

.field public final synthetic f$0:Ljava/util/List;

.field public final synthetic f$1:I


# direct methods
.method public synthetic constructor <init>(Ljava/util/List;IB)V
    .registers 4

    iput-byte p3, p0, Lfx/kotlin/compose/ComposeKt$0;->$r8$classId:B

    iput-object p1, p0, Lfx/kotlin/compose/ComposeKt$0;->f$0:Ljava/util/List;

    iput p2, p0, Lfx/kotlin/compose/ComposeKt$0;->f$1:I

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public final invoke(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 5

    iget-byte v0, p0, Lfx/kotlin/compose/ComposeKt$0;->$r8$classId:B

    iget v1, p0, Lfx/kotlin/compose/ComposeKt$0;->f$1:I

    iget-object p0, p0, Lfx/kotlin/compose/ComposeKt$0;->f$0:Ljava/util/List;

    check-cast p1, Landroidx/compose/runtime/Composer;

    check-cast p2, Ljava/lang/Integer;

    invoke-virtual {p2}, Ljava/lang/Integer;->intValue()I

    move-result p2

    packed-switch v0, :pswitch_data_0

    invoke-static {p0, v1, p1, p2}, Lfx/kotlin/compose/ComposeKt;->$r8$lambda$8cxIxUbwUk5iAmzETm7I85Lm7SI(Ljava/util/List;ILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;

    move-result-object p0

    return-object p0

    :pswitch_0
    invoke-static {p0, v1, p1, p2}, Lfx/kotlin/compose/ComposeKt;->$r8$lambda$5SnEC8cCqPxIX6zL8aYPOgxEYZY(Ljava/util/List;ILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;

    move-result-object p0

    return-object p0

    :pswitch_1
    invoke-static {p0, v1, p1, p2}, Lfx/kotlin/compose/ComposeKt;->$r8$lambda$_6jDothQDmaUbs361N5vlN_wH70(Ljava/util/List;ILandroidx/compose/runtime/Composer;I)Lkotlin/Unit;

    move-result-object p0

    return-object p0

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method
