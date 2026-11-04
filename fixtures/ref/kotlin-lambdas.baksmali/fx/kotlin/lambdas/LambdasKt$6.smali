.class public final synthetic Lfx/kotlin/lambdas/LambdasKt$6;
.super Ljava/lang/Object;
.source "D8$$SyntheticClass"

# interfaces
.implements Ljava/lang/Runnable;


# annotations
.annotation runtime Lcom/android/tools/r8/annotations/LambdaMethod;
    holder = "Lfx/kotlin/lambdas/LambdasKt;"
    method = "runLater$lambda$0"
    proto = "(Lkotlin/jvm/functions/Function0;)V"
.end annotation


# instance fields
.field public final synthetic f$0:Lkotlin/jvm/functions/Function0;


# direct methods
.method public synthetic constructor <init>(Lkotlin/jvm/functions/Function0;)V
    .registers 2

    .line 0
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput-object p1, p0, Lfx/kotlin/lambdas/LambdasKt$6;->f$0:Lkotlin/jvm/functions/Function0;

    return-void
.end method


# virtual methods
.method public final run()V
    .registers 2

    .line 0
    iget-object v0, p0, Lfx/kotlin/lambdas/LambdasKt$6;->f$0:Lkotlin/jvm/functions/Function0;

    invoke-static {v0}, Lfx/kotlin/lambdas/LambdasKt;->runLater$lambda$0(Lkotlin/jvm/functions/Function0;)V

    return-void
.end method
