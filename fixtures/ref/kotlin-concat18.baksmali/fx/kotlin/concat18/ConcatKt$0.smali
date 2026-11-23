.class public final synthetic Lfx/kotlin/concat18/ConcatKt$0;
.super Ljava/lang/Object;
.source "D8$$SyntheticClass"

# interfaces
.implements Lkotlin/jvm/functions/Function1;


# annotations
.annotation runtime Lcom/android/tools/r8/annotations/LambdaMethod;
    holder = "Lfx/kotlin/concat18/ConcatKt;"
    method = "nested$lambda$0"
    proto = "(I)Ljava/lang/CharSequence;"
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
    check-cast p1, Ljava/lang/Integer;

    invoke-virtual {p1}, Ljava/lang/Integer;->intValue()I

    move-result p1

    invoke-static {p1}, Lfx/kotlin/concat18/ConcatKt;->nested$lambda$0(I)Ljava/lang/CharSequence;

    move-result-object p1

    return-object p1
.end method
