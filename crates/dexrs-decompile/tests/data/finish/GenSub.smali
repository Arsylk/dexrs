.class public Lt/GenSub;
.super Lt/Gen;

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Lt/Gen<",
        "Ljava/lang/String;",
        ">;"
    }
.end annotation

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Lt/Gen;-><init>()V
    return-void
.end method

.method public put(Ljava/lang/String;)Ljava/lang/String;
    .registers 3
    const-string v0, "str"
    return-object v0
.end method

.method public bridge synthetic put(Ljava/lang/Object;)Ljava/lang/String;
    .registers 3
    check-cast p1, Ljava/lang/String;
    invoke-virtual {p0, p1}, Lt/GenSub;->put(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
