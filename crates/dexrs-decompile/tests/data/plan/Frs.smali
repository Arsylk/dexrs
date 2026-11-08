.class public Lt/Frs;
.super Lt/Fq;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Lt/Fq;-><init>()V
    return-void
.end method

.method public json()Ljava/lang/Object;
    .registers 2
    new-instance v0, Lorg/json/JSONObject;
    invoke-direct {v0}, Lorg/json/JSONObject;-><init>()V
    return-object v0
.end method
