.class public final synthetic Lfx/kotlin/lambdas/LambdasKt$4;
.super Ljava/lang/Object;
.source "D8$$SyntheticClass"

# interfaces
.implements Lkotlin/jvm/functions/Function1;


# annotations
.annotation runtime Lcom/android/tools/r8/annotations/LambdaMethod;
    holder = "Lfx/kotlin/lambdas/LambdasKt;"
    method = "unitLambda$lambda$0"
    proto = "(Ljava/lang/String;)Lkotlin/Unit;"
.end annotation


# direct methods
.method public synthetic constructor <init>()V
    .registers 1

    .line 0
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public final invoke(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 2

    .line 0
    check-cast p1, Ljava/lang/String;

    invoke-static {p1}, Lfx/kotlin/lambdas/LambdasKt;->unitLambda$lambda$0(Ljava/lang/String;)Lkotlin/Unit;

    move-result-object p1

    return-object p1
.end method
