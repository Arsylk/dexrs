.class public Lrv/Sub;
.super Lrv/Base;

# R8's body of a constructor it proved is never called: Base<Integer> sees Base(T) as
# Base(Integer), which `(Number) null` would not reach.
.annotation system Ldalvik/annotation/Signature;
    value = {
        "Lrv/Base<",
        "Ljava/lang/Integer;",
        ">;"
    }
.end annotation

.method public constructor <init>()V
    .registers 2
    const/4 v0, 0x0
    throw v0
.end method
