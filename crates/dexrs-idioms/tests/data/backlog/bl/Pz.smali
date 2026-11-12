.class public Lbl/Pz;
.super Ljava/lang/Object;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public static make(Ljava/lang/String;)Ljava/lang/Runnable;
    .registers 2
    new-instance v0, Lbl/Pz$1;
    invoke-direct {v0, p0}, Lbl/Pz$1;-><init>(Ljava/lang/String;)V
    return-object v0
.end method
