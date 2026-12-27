.class public final Lt/Hb;
.super Lt/Ha;

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Lt/Ha<Ljava/lang/String;>;"
    }
.end annotation

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Lt/Ha;-><init>()V
    return-void
.end method

.method public final put(Ljava/lang/String;)Ljava/lang/String;
    .registers 2
    return-object p1
.end method

.method public bridge synthetic put(Ljava/lang/Object;)Ljava/lang/String;
    .registers 2
    check-cast p1, Ljava/lang/String;
    invoke-virtual {p0, p1}, Lt/Hb;->put(Ljava/lang/String;)Ljava/lang/String;
    move-result-object p1
    return-object p1
.end method
