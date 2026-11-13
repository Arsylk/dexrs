# protobuf-lite's MessageSchema: Unsafe.putObject with an offset read from data.
.class public final Lu/Schema;
.super Ljava/lang/Object;

.field static U:Lsun/misc/Unsafe;
.field private buffer:[I

.method public put(Ljava/lang/Object;ILjava/lang/Object;)V
    .registers 8
    sget-object v0, Lu/Schema;->U:Lsun/misc/Unsafe;
    iget-object v1, p0, Lu/Schema;->buffer:[I
    aget v1, v1, p2
    int-to-long v1, v1
    invoke-virtual {v0, p1, v1, v2, p3}, Lsun/misc/Unsafe;->putObject(Ljava/lang/Object;JLjava/lang/Object;)V
    return-void
.end method
