# Calls A.f on objects of the dispatch fixture's classes.
.class public Lt/p1/D;
.super Ljava/lang/Object;

.method public static viaC()Ljava/lang/String;
    .registers 2
    new-instance v0, Lt/p2/C;
    invoke-direct {v0}, Lt/p2/C;-><init>()V
    invoke-virtual {v0}, Lt/p1/A;->f()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static viaB()Ljava/lang/String;
    .registers 2
    new-instance v0, Lt/p2/B;
    invoke-direct {v0}, Lt/p2/B;-><init>()V
    invoke-virtual {v0}, Lt/p1/A;->f()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static viaN()Ljava/lang/String;
    .registers 2
    new-instance v0, Lt/p2/N;
    invoke-direct {v0}, Lt/p2/N;-><init>()V
    invoke-virtual {v0}, Lt/p1/A;->f()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
