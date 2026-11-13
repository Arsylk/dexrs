# A class whose superclass the APK defines again over the framework's: its own members
# resolve, a search that goes on into JSONObject does not.
.class public Lc/C;
.super Lorg/json/JSONObject;

.field public own:I

.method public own()V
    .registers 1
    return-void
.end method
