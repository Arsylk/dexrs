# See Rb.smali.
.class public final Lt/RbIt;
.super Ljava/lang/Object;
.implements Ljava/util/Iterator;

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Ljava/lang/Object;",
        "Ljava/util/Iterator<",
        "Ljava/lang/String;",
        ">;"
    }
.end annotation

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public final hasNext()Z
    .registers 2
    const/4 v0, 0x0
    return v0
.end method

.method public final next()Ljava/lang/Object;
    .registers 2
    const-string v0, "x"
    return-object v0
.end method
