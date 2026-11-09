# See Fo.smali: creates Fo$In from another unit.
.class public Lt/FoNew;
.super Ljava/lang/Object;

.method public static make(Lt/Fo;)Lt/Fo$In;
    .registers 3
    new-instance v0, Lt/Fo$In;
    const/4 v1, 3
    invoke-direct {v0, p0, v1}, Lt/Fo$In;-><init>(Lt/Fo;I)V
    return-object v0
.end method
