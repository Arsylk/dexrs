# The APK defines org.json.JSONObject again over the framework's (8.1: never both).
.class public Lorg/json/JSONObject;
.super Ljava/lang/Object;

.field public bundledField:I

.method public bundledOnly()I
    .registers 2
    const/4 v0, 0x1
    return v0
.end method

.method public toString()Ljava/lang/String;
    .registers 2
    const-string v0, "bundled"
    return-object v0
.end method
