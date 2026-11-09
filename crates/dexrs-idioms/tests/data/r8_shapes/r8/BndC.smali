.class public final synthetic Lr8/BndC;
.super Ljava/lang/Object;

.implements Ljava/lang/Runnable;

.field public final synthetic f$0:Ljava/lang/String;

.method public synthetic constructor <init>(Ljava/lang/String;)V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput-object p1, p0, Lr8/BndC;->f$0:Ljava/lang/String;
    return-void
.end method

.method public final run()V
    .registers 2
    iget-object v0, p0, Lr8/BndC;->f$0:Ljava/lang/String;
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;
    return-void
.end method
