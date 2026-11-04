.class public final synthetic Lfx/java/inner/Inner$0;
.super Ljava/lang/Object;
.source "D8$$SyntheticClass"

# interfaces
.implements Lfx/java/inner/Inner$Op;


# annotations
.annotation runtime Lcom/android/tools/r8/annotations/LambdaMethod;
    holder = "Lfx/java/inner/Inner;"
    method = "lambda$nonCapturing$0"
    proto = "(I)I"
.end annotation


# direct methods
.method public synthetic constructor <init>()V
    .registers 1

    .line 0
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public final apply(I)I
    .registers 2

    .line 0
    invoke-static {p1}, Lfx/java/inner/Inner;->lambda$nonCapturing$0(I)I

    move-result p1

    return p1
.end method
