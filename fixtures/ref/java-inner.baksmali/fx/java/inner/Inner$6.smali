.class public final synthetic Lfx/java/inner/Inner$6;
.super Ljava/lang/Object;
.source "D8$$SyntheticClass"

# interfaces
.implements Ljava/util/function/Supplier;


# annotations
.annotation runtime Lcom/android/tools/r8/annotations/LambdaMethod;
    holder = "Lfx/java/inner/Inner;"
    method = "tagOf"
    proto = "()Ljava/lang/String;"
.end annotation


# direct methods
.method public synthetic constructor <init>()V
    .registers 1

    .line 0
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public final get()Ljava/lang/Object;
    .registers 2

    .line 0
    invoke-static {}, Lfx/java/inner/Inner;->$r8$lambda$BmBl5z5Gck5NI0LhuMz30uohMhM()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
