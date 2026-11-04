.class public final synthetic Lfx/kotlin/lambdas/LambdasKt$6;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Ljava/lang/Runnable;


# instance fields
.field public final synthetic $r8$classId:B

.field public final synthetic f$0:Ljava/lang/Object;


# direct methods
.method public synthetic constructor <init>(Ljava/lang/Object;B)V
    .registers 3

    iput-byte p2, p0, Lfx/kotlin/lambdas/LambdasKt$6;->$r8$classId:B

    iput-object p1, p0, Lfx/kotlin/lambdas/LambdasKt$6;->f$0:Ljava/lang/Object;

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public final run()V
    .registers 2

    iget-byte v0, p0, Lfx/kotlin/lambdas/LambdasKt$6;->$r8$classId:B

    iget-object p0, p0, Lfx/kotlin/lambdas/LambdasKt$6;->f$0:Ljava/lang/Object;

    packed-switch v0, :pswitch_data_0

    check-cast p0, Ljava/lang/String;

    invoke-static {p0}, Lfx/kotlin/lambdas/LambdasKt;->$r8$lambda$Lg5duklkHm_to_m-xJNT6bi6y9c(Ljava/lang/String;)V

    return-void

    :pswitch_0
    check-cast p0, Lkotlin/jvm/functions/Function0;

    invoke-static {p0}, Lfx/kotlin/lambdas/LambdasKt;->$r8$lambda$KwTs3xzfc4qeEFc0nx4fM3tuyYw(Lkotlin/jvm/functions/Function0;)V

    return-void

    nop

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_0
    .end packed-switch
.end method
