# A class whose run()V is inherited by U, which implements Runnable: the link U makes
# between Runnable.run and S.run puts S.run in a framework group, so of S's two run()
# methods sharing one parameter list, run()I is the one renamed.

.class public Lt/S;
.super Ljava/lang/Object;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public run()V
    .registers 1
    return-void
.end method

.method public run()I
    .registers 2
    const/4 v0, 0x0
    return v0
.end method
