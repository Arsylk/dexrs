.class public final synthetic Lfx/kotlin/functions/FunctionsKt$2;
.super Ljava/lang/Object;
.source "D8$$SyntheticClass"

# interfaces
.implements Lkotlin/jvm/functions/Function1;


# annotations
.annotation runtime Lcom/android/tools/r8/annotations/LambdaMethod;
    holder = "Lfx/kotlin/functions/FunctionsKt;"
    method = "compose$lambda$0"
    proto = "(Lkotlin/jvm/functions/Function1;Lkotlin/jvm/functions/Function1;I)I"
.end annotation


# instance fields
.field public final synthetic f$0:Lkotlin/jvm/functions/Function1;

.field public final synthetic f$1:Lkotlin/jvm/functions/Function1;


# direct methods
.method public synthetic constructor <init>(Lkotlin/jvm/functions/Function1;Lkotlin/jvm/functions/Function1;)V
    .registers 3

    .line 0
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput-object p1, p0, Lfx/kotlin/functions/FunctionsKt$2;->f$0:Lkotlin/jvm/functions/Function1;

    iput-object p2, p0, Lfx/kotlin/functions/FunctionsKt$2;->f$1:Lkotlin/jvm/functions/Function1;

    return-void
.end method


# virtual methods
.method public final invoke(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 4

    .line 0
    iget-object v0, p0, Lfx/kotlin/functions/FunctionsKt$2;->f$0:Lkotlin/jvm/functions/Function1;

    iget-object v1, p0, Lfx/kotlin/functions/FunctionsKt$2;->f$1:Lkotlin/jvm/functions/Function1;

    check-cast p1, Ljava/lang/Integer;

    invoke-virtual {p1}, Ljava/lang/Integer;->intValue()I

    move-result p1

    invoke-static {v0, v1, p1}, Lfx/kotlin/functions/FunctionsKt;->compose$lambda$0(Lkotlin/jvm/functions/Function1;Lkotlin/jvm/functions/Function1;I)I

    move-result p1

    invoke-static {p1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object p1

    return-object p1
.end method
