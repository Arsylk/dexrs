.class public final synthetic Lfx/kotlin/lambdas/LambdasKt$12;
.super Ljava/lang/Object;
.source "D8$$SyntheticClass"

# interfaces
.implements Lkotlin/jvm/functions/Function1;


# annotations
.annotation runtime Lcom/android/tools/r8/annotations/LambdaMethod;
    holder = "Lfx/kotlin/lambdas/LambdasKt;"
    method = "references$lambda$0$0"
    proto = "(Lkotlin/reflect/KFunction;Lfx/kotlin/lambdas/Scaler;I)I"
.end annotation


# instance fields
.field public final synthetic f$0:Lkotlin/reflect/KFunction;

.field public final synthetic f$1:Lfx/kotlin/lambdas/Scaler;


# direct methods
.method public synthetic constructor <init>(Lkotlin/reflect/KFunction;Lfx/kotlin/lambdas/Scaler;)V
    .registers 3

    .line 0
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput-object p1, p0, Lfx/kotlin/lambdas/LambdasKt$12;->f$0:Lkotlin/reflect/KFunction;

    iput-object p2, p0, Lfx/kotlin/lambdas/LambdasKt$12;->f$1:Lfx/kotlin/lambdas/Scaler;

    return-void
.end method


# virtual methods
.method public final invoke(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 4

    .line 0
    iget-object v0, p0, Lfx/kotlin/lambdas/LambdasKt$12;->f$0:Lkotlin/reflect/KFunction;

    iget-object v1, p0, Lfx/kotlin/lambdas/LambdasKt$12;->f$1:Lfx/kotlin/lambdas/Scaler;

    check-cast p1, Ljava/lang/Integer;

    invoke-virtual {p1}, Ljava/lang/Integer;->intValue()I

    move-result p1

    invoke-static {v0, v1, p1}, Lfx/kotlin/lambdas/LambdasKt;->$r8$lambda$4M-RsmHqNbvCdRXxHDwYFihgNgk(Lkotlin/reflect/KFunction;Lfx/kotlin/lambdas/Scaler;I)I

    move-result p1

    invoke-static {p1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object p1

    return-object p1
.end method
