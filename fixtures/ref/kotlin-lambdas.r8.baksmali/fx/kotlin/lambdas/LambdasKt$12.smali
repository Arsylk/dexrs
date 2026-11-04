.class public final synthetic Lfx/kotlin/lambdas/LambdasKt$12;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Lkotlin/jvm/functions/Function1;


# instance fields
.field public final synthetic f$0:I


# direct methods
.method public synthetic constructor <init>(I)V
    .registers 2

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput p1, p0, Lfx/kotlin/lambdas/LambdasKt$12;->f$0:I

    return-void
.end method


# virtual methods
.method public final invoke(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 2

    check-cast p1, Ljava/lang/Integer;

    invoke-virtual {p1}, Ljava/lang/Integer;->intValue()I

    move-result p1

    iget p0, p0, Lfx/kotlin/lambdas/LambdasKt$12;->f$0:I

    invoke-static {p0, p1}, Lfx/kotlin/lambdas/LambdasKt;->$r8$lambda$Aef5fv43pWXLKNiP0QZkt3Zw6gg(II)Lkotlin/jvm/functions/Function1;

    move-result-object p0

    return-object p0
.end method
