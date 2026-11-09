# See Pb.smali: Pc.m(String) creates the anonymous class Pc$1 capturing its parameter.
.class public Lt/Pc;
.super Ljava/lang/Object;
.source "SourceFile"

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public static m(Ljava/lang/String;)Ljava/lang/Runnable;
    .registers 2
    new-instance v0, Lt/Pc$1;
    invoke-direct {v0, p0}, Lt/Pc$1;-><init>(Ljava/lang/String;)V
    return-object v0
.end method
