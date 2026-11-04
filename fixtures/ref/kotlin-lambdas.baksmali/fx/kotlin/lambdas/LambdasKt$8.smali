.class public final synthetic Lfx/kotlin/lambdas/LambdasKt$8;
.super Ljava/lang/Object;
.source "D8$$SyntheticClass"

# interfaces
.implements Lfx/kotlin/lambdas/Transformer;


# annotations
.annotation runtime Lcom/android/tools/r8/annotations/LambdaMethod;
    holder = "Lfx/kotlin/lambdas/LambdasKt;"
    method = "useTransformer$lambda$0"
    proto = "(I)I"
.end annotation


# direct methods
.method public synthetic constructor <init>()V
    .registers 1

    .line 0
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public final transform(I)I
    .registers 2

    .line 0
    invoke-static {p1}, Lfx/kotlin/lambdas/LambdasKt;->useTransformer$lambda$0(I)I

    move-result p1

    return p1
.end method
