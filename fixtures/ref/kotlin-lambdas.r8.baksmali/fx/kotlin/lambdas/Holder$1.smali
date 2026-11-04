.class public final synthetic Lfx/kotlin/lambdas/Holder$1;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Lkotlin/jvm/functions/Function1;


# instance fields
.field public final synthetic f$0:Lfx/kotlin/lambdas/Holder;


# direct methods
.method public synthetic constructor <init>(Lfx/kotlin/lambdas/Holder;)V
    .registers 2

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput-object p1, p0, Lfx/kotlin/lambdas/Holder$1;->f$0:Lfx/kotlin/lambdas/Holder;

    return-void
.end method


# virtual methods
.method public final invoke(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 2

    check-cast p1, Ljava/lang/Integer;

    invoke-virtual {p1}, Ljava/lang/Integer;->intValue()I

    move-result p1

    iget-object p0, p0, Lfx/kotlin/lambdas/Holder$1;->f$0:Lfx/kotlin/lambdas/Holder;

    invoke-static {p0, p1}, Lfx/kotlin/lambdas/Holder;->$r8$lambda$S5sOyK8ypNQCCSj2-rWl3WJoRdE(Lfx/kotlin/lambdas/Holder;I)I

    move-result p0

    invoke-static {p0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object p0

    return-object p0
.end method
