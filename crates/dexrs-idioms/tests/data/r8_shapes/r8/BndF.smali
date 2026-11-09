.class public final synthetic Lr8/BndF;
.super Ljava/lang/Object;

.implements Ljava/lang/Runnable;

.field public final synthetic f$0:Ljava/lang/Thread;

.method public synthetic constructor <init>(Ljava/lang/Thread;)V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput-object p1, p0, Lr8/BndF;->f$0:Ljava/lang/Thread;
    return-void
.end method

.method public final run()V
    .registers 2
    iget-object v0, p0, Lr8/BndF;->f$0:Ljava/lang/Thread;
    invoke-virtual {v0}, Ljava/lang/Thread;->start()V
    return-void
.end method
