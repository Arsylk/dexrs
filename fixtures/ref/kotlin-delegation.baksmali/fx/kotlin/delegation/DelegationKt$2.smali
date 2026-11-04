.class public final synthetic Lfx/kotlin/delegation/DelegationKt$2;
.super Ljava/lang/Object;
.source "D8$$SyntheticClass"

# interfaces
.implements Lkotlin/jvm/functions/Function0;


# annotations
.annotation runtime Lcom/android/tools/r8/annotations/LambdaMethod;
    holder = "Lfx/kotlin/delegation/DelegationKt;"
    method = "topLazy_delegate$lambda$0"
    proto = "()Ljava/util/List;"
.end annotation


# direct methods
.method public synthetic constructor <init>()V
    .registers 1

    .line 0
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public final invoke()Ljava/lang/Object;
    .registers 2

    .line 0
    invoke-static {}, Lfx/kotlin/delegation/DelegationKt;->topLazy_delegate$lambda$0()Ljava/util/List;

    move-result-object v0

    return-object v0
.end method
