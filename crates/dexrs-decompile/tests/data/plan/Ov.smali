# get()String implements Supplier.get()Object through the bridge: it may declare nothing.
.class public Lt/Ov;
.super Ljava/lang/Object;
.implements Ljava/util/function/Supplier;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public get()Ljava/lang/String;
    .registers 2
    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/io/IOException;
        }
    .end annotation
    invoke-static {}, Lt/T;->io()V
    const/4 v0, 0x0
    return-object v0
.end method

.method public bridge synthetic get()Ljava/lang/Object;
    .registers 2
    invoke-virtual {p0}, Lt/Ov;->get()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

# run() overrides nothing here, but OvSub implements Runnable with it.
.method public run()V
    .registers 1
    invoke-static {}, Lt/T;->io()V
    return-void
.end method
