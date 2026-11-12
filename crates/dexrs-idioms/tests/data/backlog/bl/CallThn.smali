.class public Lbl/CallThn;
.super Ljava/lang/Object;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public static run()Ljava/lang/String;
    .registers 2
    :try_start
    new-instance v0, Lbl/ThnCalled;
    invoke-direct {v0}, Lbl/ThnCalled;-><init>()V
    :try_end
    .catch Ljava/lang/NullPointerException; {:try_start .. :try_end} :npe
    const-string v0, "made"
    return-object v0
    :npe
    move-exception v0
    const-string v0, "npe"
    return-object v0
.end method
