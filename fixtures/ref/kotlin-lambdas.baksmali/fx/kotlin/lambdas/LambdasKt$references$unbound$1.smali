.class final synthetic Lfx/kotlin/lambdas/LambdasKt$references$unbound$1;
.super Lkotlin/jvm/internal/FunctionReferenceImpl;
.source "Lambdas.kt"

# interfaces
.implements Lkotlin/jvm/functions/Function2;


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lfx/kotlin/lambdas/LambdasKt;->references(Ljava/util/List;Lfx/kotlin/lambdas/Scaler;)Ljava/lang/String;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x1018
    name = null
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Lkotlin/jvm/internal/FunctionReferenceImpl;",
        "Lkotlin/jvm/functions/Function2<",
        "Lfx/kotlin/lambdas/Scaler;",
        "Ljava/lang/Integer;",
        "Ljava/lang/Integer;",
        ">;"
    }
.end annotation

.annotation runtime Lkotlin/Metadata;
    k = 0x3
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x530
.end annotation


# static fields
.field public static final INSTANCE:Lfx/kotlin/lambdas/LambdasKt$references$unbound$1;


# direct methods
.method static constructor <clinit>()V
    .registers 1

    new-instance v0, Lfx/kotlin/lambdas/LambdasKt$references$unbound$1;

    invoke-direct {v0}, Lfx/kotlin/lambdas/LambdasKt$references$unbound$1;-><init>()V

    sput-object v0, Lfx/kotlin/lambdas/LambdasKt$references$unbound$1;->INSTANCE:Lfx/kotlin/lambdas/LambdasKt$references$unbound$1;

    return-void
.end method

.method constructor <init>()V
    .registers 7

    const-class v2, Lfx/kotlin/lambdas/Scaler;

    const-string v4, "scale(I)I"

    const/4 v5, 0x0

    const/4 v1, 0x2

    const-string v3, "scale"

    move-object v0, p0

    invoke-direct/range {v0 .. v5}, Lkotlin/jvm/internal/FunctionReferenceImpl;-><init>(ILjava/lang/Class;Ljava/lang/String;Ljava/lang/String;I)V

    return-void
.end method


# virtual methods
.method public final invoke(Lfx/kotlin/lambdas/Scaler;I)Ljava/lang/Integer;
    .registers 4
    .param p1, "p0"    # Lfx/kotlin/lambdas/Scaler;
    .param p2, "p1"    # I

    const-string v0, "p0"

    invoke-static {p1, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 66
    invoke-virtual {p1, p2}, Lfx/kotlin/lambdas/Scaler;->scale(I)I

    move-result v0

    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v0

    return-object v0
.end method

.method public bridge synthetic invoke(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 5
    .param p1, "p1"    # Ljava/lang/Object;
    .param p2, "p2"    # Ljava/lang/Object;

    .line 66
    move-object v0, p1

    check-cast v0, Lfx/kotlin/lambdas/Scaler;

    move-object v1, p2

    check-cast v1, Ljava/lang/Number;

    invoke-virtual {v1}, Ljava/lang/Number;->intValue()I

    move-result v1

    invoke-virtual {p0, v0, v1}, Lfx/kotlin/lambdas/LambdasKt$references$unbound$1;->invoke(Lfx/kotlin/lambdas/Scaler;I)Ljava/lang/Integer;

    move-result-object v0

    return-object v0
.end method
