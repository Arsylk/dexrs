# Bs extends Bx<String>: if(String) and the bridge if(Object) javac regenerates.
.class public Lt/Bs;
.super Lt/Bx;

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Lt/Bx<",
        "Ljava/lang/String;",
        ">;"
    }
.end annotation

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Lt/Bx;-><init>()V
    return-void
.end method

.method public if(Ljava/lang/String;)Ljava/lang/String;
    .registers 3
    const-string v0, "str"
    return-object v0
.end method

.method public bridge synthetic if(Ljava/lang/Object;)Ljava/lang/String;
    .registers 3
    check-cast p1, Ljava/lang/String;
    invoke-virtual {p0, p1}, Lt/Bs;->if(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
