# See Io.smali: reads Io$Leak's outer field from another unit.
.class public Lt/IoR;
.super Ljava/lang/Object;

.method public static outerOf(Lt/Io$Leak;)Lt/Io;
    .registers 2
    iget-object v0, p0, Lt/Io$Leak;->b:Lt/Io;
    return-object v0
.end method
