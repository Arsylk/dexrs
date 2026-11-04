.class public final synthetic Lfx/java/inner/Inner$3;
.super Ljava/lang/Object;
.source "D8$$SyntheticClass"

# interfaces
.implements Ljava/util/function/Function;


# annotations
.annotation runtime Lcom/android/tools/r8/annotations/LambdaMethod;
    holder = "Lfx/java/inner/Inner;"
    method = "lambda$arrayConstructorRef$0"
    proto = "(Ljava/lang/Integer;)[I"
.end annotation


# direct methods
.method public synthetic constructor <init>()V
    .registers 1

    .line 0
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public final apply(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 2

    .line 0
    check-cast p1, Ljava/lang/Integer;

    invoke-static {p1}, Lfx/java/inner/Inner;->lambda$arrayConstructorRef$0(Ljava/lang/Integer;)[I

    move-result-object p1

    return-object p1
.end method
