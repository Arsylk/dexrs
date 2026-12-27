.class public Ln/ColUse;
.super Ljava/lang/Object;

.field public static last:Ln/Col$1;

.method public static first()Ln/Col;
    .registers 2
    sget-object v0, Ln/Col;->V:[Ln/Col;
    const/4 v1, 0x0
    aget-object v0, v0, v1
    return-object v0
.end method

.method public static red()I
    .registers 2
    sget-object v0, Ln/Col;->RED:Ln/Col$1;
    sput-object v0, Ln/ColUse;->last:Ln/Col$1;
    invoke-virtual {v0}, Ln/Col;->size()I
    move-result v1
    return v1
.end method
