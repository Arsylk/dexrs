.class public Ln/St;
.super Ln/St0;

.field private g:Ljava/lang/String;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ln/St0;-><init>()V
    return-void
.end method

.method public static get()I
    .registers 1
    sget v0, Ln/St;->g:I
    return v0
.end method
