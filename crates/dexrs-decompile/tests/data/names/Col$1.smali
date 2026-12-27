.class final enum Ln/Col$1;
.super Ln/Col;

.annotation system Ldalvik/annotation/EnclosingClass;
    value = Ln/Col;
.end annotation
.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x4010
    name = null
.end annotation

.method constructor <init>(Ljava/lang/String;I)V
    .registers 3
    invoke-direct {p0, p1, p2}, Ln/Col;-><init>(Ljava/lang/String;I)V
    return-void
.end method

.method public size()I
    .registers 2
    const/4 v0, 0x3
    return v0
.end method
