.class public Ln/Amb;
.super Ljava/lang/Object;

.method public synthetic constructor <init>(Ljava/lang/String;ILjava/lang/Void;)V
    .registers 4
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public synthetic constructor <init>(Ljava/util/List;ILjava/lang/Void;)V
    .registers 4
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public static make()Ln/Amb;
    .registers 4
    new-instance v0, Ln/Amb;
    const/4 v1, 0x0
    const/4 v2, 0x7
    invoke-direct {v0, v1, v2, v1}, Ln/Amb;-><init>(Ljava/lang/String;ILjava/lang/Void;)V
    return-object v0
.end method
