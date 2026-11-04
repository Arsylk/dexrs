.class public final synthetic Lfx/kotlin/lambdas/LambdasKt$7;
.super Ljava/lang/Object;
.source "D8$$SyntheticClass"

# interfaces
.implements Ljava/util/concurrent/Callable;


# annotations
.annotation runtime Lcom/android/tools/r8/annotations/LambdaMethod;
    holder = "Lfx/kotlin/lambdas/LambdasKt;"
    method = "callable$lambda$0"
    proto = "(I)Ljava/lang/Integer;"
.end annotation


# instance fields
.field public final synthetic f$0:I


# direct methods
.method public synthetic constructor <init>(I)V
    .registers 2

    .line 0
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput p1, p0, Lfx/kotlin/lambdas/LambdasKt$7;->f$0:I

    return-void
.end method


# virtual methods
.method public final call()Ljava/lang/Object;
    .registers 2

    .line 0
    iget v0, p0, Lfx/kotlin/lambdas/LambdasKt$7;->f$0:I

    invoke-static {v0}, Lfx/kotlin/lambdas/LambdasKt;->callable$lambda$0(I)Ljava/lang/Integer;

    move-result-object v0

    return-object v0
.end method
