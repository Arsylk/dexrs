.class public final synthetic Lfx/kotlin/lambdas/LambdasKt$10;
.super Ljava/lang/Object;
.source "D8$$SyntheticClass"

# interfaces
.implements Ljava/lang/Runnable;


# annotations
.annotation runtime Lcom/android/tools/r8/annotations/LambdaMethod;
    holder = "Lfx/kotlin/lambdas/LambdasKt;"
    method = "runnable$lambda$0"
    proto = "(Ljava/lang/String;)V"
.end annotation


# instance fields
.field public final synthetic f$0:Ljava/lang/String;


# direct methods
.method public synthetic constructor <init>(Ljava/lang/String;)V
    .registers 2

    .line 0
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput-object p1, p0, Lfx/kotlin/lambdas/LambdasKt$10;->f$0:Ljava/lang/String;

    return-void
.end method


# virtual methods
.method public final run()V
    .registers 2

    .line 0
    iget-object v0, p0, Lfx/kotlin/lambdas/LambdasKt$10;->f$0:Ljava/lang/String;

    invoke-static {v0}, Lfx/kotlin/lambdas/LambdasKt;->runnable$lambda$0(Ljava/lang/String;)V

    return-void
.end method
