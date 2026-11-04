.class public final synthetic Lfx/kotlin/lambdas/Holder$0;
.super Ljava/lang/Object;
.source "D8$$SyntheticClass"

# interfaces
.implements Lkotlin/jvm/functions/Function0;


# annotations
.annotation runtime Lcom/android/tools/r8/annotations/LambdaMethod;
    holder = "Lfx/kotlin/lambdas/Holder;"
    method = "maker$lambda$0"
    proto = "(Lfx/kotlin/lambdas/Holder;)I"
.end annotation


# instance fields
.field public final synthetic f$0:Lfx/kotlin/lambdas/Holder;


# direct methods
.method public synthetic constructor <init>(Lfx/kotlin/lambdas/Holder;)V
    .registers 2

    .line 0
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput-object p1, p0, Lfx/kotlin/lambdas/Holder$0;->f$0:Lfx/kotlin/lambdas/Holder;

    return-void
.end method


# virtual methods
.method public final invoke()Ljava/lang/Object;
    .registers 2

    .line 0
    iget-object v0, p0, Lfx/kotlin/lambdas/Holder$0;->f$0:Lfx/kotlin/lambdas/Holder;

    invoke-static {v0}, Lfx/kotlin/lambdas/Holder;->maker$lambda$0(Lfx/kotlin/lambdas/Holder;)I

    move-result v0

    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v0

    return-object v0
.end method
