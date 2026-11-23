.class public final synthetic Lfx/kotlin/runtime/RuntimeKt$0;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Lkotlin/jvm/functions/Function0;


# instance fields
.field public final synthetic $r8$classId:B


# direct methods
.method public synthetic constructor <init>(B)V
    .registers 2

    iput-byte p1, p0, Lfx/kotlin/runtime/RuntimeKt$0;->$r8$classId:B

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public final invoke()Ljava/lang/Object;
    .registers 1

    iget-byte p0, p0, Lfx/kotlin/runtime/RuntimeKt$0;->$r8$classId:B

    packed-switch p0, :pswitch_data_0

    invoke-static {}, Lfx/kotlin/runtime/RuntimeKt;->$r8$lambda$HvRsmQUDGm7uqLLokxzatPUkMrY()Lkotlin/Result;

    move-result-object p0

    return-object p0

    :pswitch_0
    invoke-static {}, Lfx/kotlin/runtime/RuntimeKt;->$r8$lambda$rOhguRg18Uw8Q-1DFzAzKZ90_tQ()Lkotlin/Result;

    move-result-object p0

    return-object p0

    nop

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_0
    .end packed-switch
.end method
