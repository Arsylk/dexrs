.class public final synthetic Lfx/kotlin/lambdas/Holder$1;
.super Ljava/lang/Object;
.source "D8$$SyntheticClass"

# interfaces
.implements Lkotlin/jvm/functions/Function1;


# annotations
.annotation runtime Lcom/android/tools/r8/annotations/LambdaMethod;
    holder = "Lfx/kotlin/lambdas/Holder;"
    method = "inc$lambda$0"
    proto = "(Lfx/kotlin/lambdas/Holder;I)I"
.end annotation


# instance fields
.field public final synthetic f$0:Lfx/kotlin/lambdas/Holder;


# direct methods
.method public synthetic constructor <init>(Lfx/kotlin/lambdas/Holder;)V
    .registers 2

    .line 0
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput-object p1, p0, Lfx/kotlin/lambdas/Holder$1;->f$0:Lfx/kotlin/lambdas/Holder;

    return-void
.end method


# virtual methods
.method public final invoke(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3

    .line 0
    iget-object v0, p0, Lfx/kotlin/lambdas/Holder$1;->f$0:Lfx/kotlin/lambdas/Holder;

    check-cast p1, Ljava/lang/Integer;

    invoke-virtual {p1}, Ljava/lang/Integer;->intValue()I

    move-result p1

    invoke-static {v0, p1}, Lfx/kotlin/lambdas/Holder;->inc$lambda$0(Lfx/kotlin/lambdas/Holder;I)I

    move-result p1

    invoke-static {p1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object p1

    return-object p1
.end method
