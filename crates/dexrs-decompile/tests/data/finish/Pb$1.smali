# See Pb.smali: the anonymous class Pb.m() creates, which PbUse names.
.class final Lt/Pb$1;
.super Ljava/lang/Object;
.source "SourceFile"

.implements Ljava/lang/Runnable;

.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lt/Pb;->m()Ljava/lang/Runnable;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x10
    name = null
.end annotation

.method constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public run()V
    .registers 3
    invoke-static {}, Ljava/lang/System;->nanoTime()J
    move-result-wide v0
    invoke-static {v0, v1}, Ljava/lang/String;->valueOf(J)Ljava/lang/String;
    move-result-object v0
    new-instance v1, Lt/Pb$1$1;
    invoke-direct {v1, v0}, Lt/Pb$1$1;-><init>(Ljava/lang/String;)V
    invoke-interface {v1}, Ljava/lang/Runnable;->run()V
    return-void
.end method
