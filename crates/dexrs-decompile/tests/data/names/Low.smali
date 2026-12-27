.class public Lq/Low;
.super Ln/Prot;

.field private f:Ljava/lang/String;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ln/Prot;-><init>()V
    return-void
.end method

.method public get()I
    .registers 2
    iget v0, p0, Ln/Prot;->f:I
    return v0
.end method
