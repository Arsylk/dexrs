.class public Lbl/Thn2;
.super Lbl/NB2;

.method public constructor <init>()V
    .registers 2
    const-string v0, "s"
    invoke-direct {p0, v0}, Lbl/NB2;-><init>(Ljava/lang/String;)V
    return-void
.end method

.method constructor <init>(J)V
    .registers 4
    const/4 v0, 0x0
    throw v0
.end method
