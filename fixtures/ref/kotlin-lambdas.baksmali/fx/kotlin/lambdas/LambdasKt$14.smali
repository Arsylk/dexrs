.class public final synthetic Lfx/kotlin/lambdas/LambdasKt$14;
.super Ljava/lang/Object;
.source "D8$$SyntheticClass"

# interfaces
.implements Lkotlin/jvm/functions/Function1;


# annotations
.annotation runtime Lcom/android/tools/r8/annotations/LambdaMethod;
    holder = "Lfx/kotlin/lambdas/LambdasKt;"
    method = "curried$lambda$0$0"
    proto = "(III)I"
.end annotation


# instance fields
.field public final synthetic f$0:I

.field public final synthetic f$1:I


# direct methods
.method public synthetic constructor <init>(II)V
    .registers 3

    .line 0
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput p1, p0, Lfx/kotlin/lambdas/LambdasKt$14;->f$0:I

    iput p2, p0, Lfx/kotlin/lambdas/LambdasKt$14;->f$1:I

    return-void
.end method


# virtual methods
.method public final invoke(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 4

    .line 0
    iget v0, p0, Lfx/kotlin/lambdas/LambdasKt$14;->f$0:I

    iget v1, p0, Lfx/kotlin/lambdas/LambdasKt$14;->f$1:I

    check-cast p1, Ljava/lang/Integer;

    invoke-virtual {p1}, Ljava/lang/Integer;->intValue()I

    move-result p1

    invoke-static {v0, v1, p1}, Lfx/kotlin/lambdas/LambdasKt;->$r8$lambda$qJZoEK_GGU4k0VvqxwhAk7f8AwI(III)I

    move-result p1

    invoke-static {p1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object p1

    return-object p1
.end method
