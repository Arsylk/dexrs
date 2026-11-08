# A field `t` whose class calls a method of package t: renamed.
.class public Lt/Fr;
.super Ljava/lang/Object;

.field public t:I

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public call()V
    .registers 1
    invoke-static {}, Lt/T;->plain()V
    return-void
.end method
