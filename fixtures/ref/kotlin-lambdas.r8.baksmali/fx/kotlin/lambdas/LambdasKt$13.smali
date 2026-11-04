.class public final synthetic Lfx/kotlin/lambdas/LambdasKt$13;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Lkotlin/jvm/functions/Function1;


# instance fields
.field public final synthetic f$0:I

.field public final synthetic f$1:I


# direct methods
.method public synthetic constructor <init>(II)V
    .registers 3

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput p1, p0, Lfx/kotlin/lambdas/LambdasKt$13;->f$0:I

    iput p2, p0, Lfx/kotlin/lambdas/LambdasKt$13;->f$1:I

    return-void
.end method


# virtual methods
.method public final invoke(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3

    check-cast p1, Ljava/lang/Integer;

    invoke-virtual {p1}, Ljava/lang/Integer;->intValue()I

    move-result p1

    iget v0, p0, Lfx/kotlin/lambdas/LambdasKt$13;->f$0:I

    iget p0, p0, Lfx/kotlin/lambdas/LambdasKt$13;->f$1:I

    invoke-static {v0, p0, p1}, Lfx/kotlin/lambdas/LambdasKt;->$r8$lambda$qJZoEK_GGU4k0VvqxwhAk7f8AwI(III)I

    move-result p0

    invoke-static {p0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object p0

    return-object p0
.end method
