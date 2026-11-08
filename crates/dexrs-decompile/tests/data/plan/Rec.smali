# `record` is a restricted identifier (JLS §3.9): no class may be called that.
.class public Lt/record;
.super Ljava/lang/Object;

.method public static make()Lt/record;
    .registers 1
    const/4 v0, 0x0
    return-object v0
.end method
