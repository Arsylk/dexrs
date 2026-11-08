.class public Lt/ObImpl;
.super Ljava/lang/Object;
.implements Lt/Ob;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public run()I
    .registers 2
    invoke-static {}, Lt/Cst;->compute()I
    move-result v0
    return v0
.end method
