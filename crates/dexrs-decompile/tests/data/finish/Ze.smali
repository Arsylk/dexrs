# See Zb.smali: a final compare(String, String), which Zf's bridge calls.
.class public Lt/Ze;
.super Ljava/lang/Object;
.source "SourceFile"

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public final compare(Ljava/lang/String;Ljava/lang/String;)I
    .registers 5
    invoke-virtual {p2}, Ljava/lang/String;->length()I
    move-result v0
    invoke-virtual {p1}, Ljava/lang/String;->length()I
    move-result v1
    sub-int/2addr v0, v1
    return v0
.end method
