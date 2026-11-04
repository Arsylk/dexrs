.class public final synthetic Lfx/java/inner/Inner$5;
.super Ljava/lang/Object;
.source "D8$$SyntheticClass"

# interfaces
.implements Ljava/lang/Runnable;


# annotations
.annotation runtime Lcom/android/tools/r8/annotations/LambdaMethod;
    holder = "Lfx/java/inner/Inner;"
    method = "lambda$mutating$0"
    proto = "()V"
.end annotation


# instance fields
.field public final synthetic f$0:Lfx/java/inner/Inner;


# direct methods
.method public synthetic constructor <init>(Lfx/java/inner/Inner;)V
    .registers 2

    .line 0
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput-object p1, p0, Lfx/java/inner/Inner$5;->f$0:Lfx/java/inner/Inner;

    return-void
.end method


# virtual methods
.method public final run()V
    .registers 2

    .line 0
    iget-object v0, p0, Lfx/java/inner/Inner$5;->f$0:Lfx/java/inner/Inner;

    invoke-static {v0}, Lfx/java/inner/Inner;->$r8$lambda$vKIie_JCH1WxaS8chPS3sgwihXA(Lfx/java/inner/Inner;)V

    return-void
.end method
