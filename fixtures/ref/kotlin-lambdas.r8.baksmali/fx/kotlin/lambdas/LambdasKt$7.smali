.class public final synthetic Lfx/kotlin/lambdas/LambdasKt$7;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Ljava/util/concurrent/Callable;


# instance fields
.field public final synthetic f$0:I


# direct methods
.method public synthetic constructor <init>(I)V
    .registers 2

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput p1, p0, Lfx/kotlin/lambdas/LambdasKt$7;->f$0:I

    return-void
.end method


# virtual methods
.method public final call()Ljava/lang/Object;
    .registers 1

    iget p0, p0, Lfx/kotlin/lambdas/LambdasKt$7;->f$0:I

    invoke-static {p0}, Lfx/kotlin/lambdas/LambdasKt;->$r8$lambda$TehjyVZH1eWgoev5ls-6cLC4NI8(I)Ljava/lang/Integer;

    move-result-object p0

    return-object p0
.end method
