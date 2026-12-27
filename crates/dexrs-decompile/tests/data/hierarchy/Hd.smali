# R8 merged a covariant bridge into its target and dropped the flags.
.class public Lt/Hd;
.super Ljava/lang/Object;
.implements Lt/Hi;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public final a(I)Ljava/lang/CharSequence;
    .registers 3
    const-string v0, "a"
    return-object v0
.end method

.method public final a(I)Ljava/lang/String;
    .registers 3
    const-string v0, "a"
    return-object v0
.end method

.method public b()I
    .registers 2
    const/4 v0, 0x1
    return v0
.end method
