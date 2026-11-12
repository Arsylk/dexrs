.class public final Ls/T;
.super Ljava/lang/Object;
.source "T.java"

.field final tag:Ljava/lang/String;

.method public constructor <init>()V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    const-string v0, "tagged"
    iput-object v0, p0, Ls/T;->tag:Ljava/lang/String;
    return-void
.end method

.method static pure(I)I
    .registers 2
    mul-int/lit8 v0, p0, 3
    return v0
.end method
