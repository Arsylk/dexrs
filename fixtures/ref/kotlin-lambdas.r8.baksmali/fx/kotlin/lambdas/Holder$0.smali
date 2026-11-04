.class public final synthetic Lfx/kotlin/lambdas/Holder$0;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Lkotlin/jvm/functions/Function0;


# instance fields
.field public final synthetic $r8$classId:B

.field public final synthetic f$0:Ljava/lang/Object;


# direct methods
.method public synthetic constructor <init>(Ljava/lang/Object;B)V
    .registers 3

    iput-byte p2, p0, Lfx/kotlin/lambdas/Holder$0;->$r8$classId:B

    iput-object p1, p0, Lfx/kotlin/lambdas/Holder$0;->f$0:Ljava/lang/Object;

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public final invoke()Ljava/lang/Object;
    .registers 2

    iget-byte v0, p0, Lfx/kotlin/lambdas/Holder$0;->$r8$classId:B

    iget-object p0, p0, Lfx/kotlin/lambdas/Holder$0;->f$0:Ljava/lang/Object;

    packed-switch v0, :pswitch_data_0

    check-cast p0, Lkotlin/jvm/internal/Ref$IntRef;

    invoke-static {p0}, Lfx/kotlin/lambdas/LambdasKt;->$r8$lambda$RpUCm9fsdoP0LZum4BXFnDVhfMo(Lkotlin/jvm/internal/Ref$IntRef;)I

    move-result p0

    :goto_0
    invoke-static {p0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object p0

    return-object p0

    :pswitch_0
    check-cast p0, Lfx/kotlin/lambdas/Holder;

    invoke-static {p0}, Lfx/kotlin/lambdas/Holder;->$r8$lambda$ZmzbrTngBi8Vgdg3nWgshHXa4hM(Lfx/kotlin/lambdas/Holder;)I

    move-result p0

    goto :goto_0

    nop

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_0
    .end packed-switch
.end method
