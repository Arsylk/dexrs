.class public abstract Lr8/BStub;
.super Landroid/os/Binder;
.implements Landroid/os/IInterface;

.method public constructor <init>()V
    .registers 2
    invoke-direct {p0}, Landroid/os/Binder;-><init>()V
    const-string v0, "r8.IStub"
    invoke-virtual {p0, p0, v0}, Lr8/BStub;->attachInterface(Landroid/os/IInterface;Ljava/lang/String;)V
    return-void
.end method

.method public asBinder()Landroid/os/IBinder;
    .registers 1
    return-object p0
.end method
