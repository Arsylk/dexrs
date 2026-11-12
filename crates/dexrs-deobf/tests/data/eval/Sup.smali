# invoke-super fixture: G.m, P.m overriding it, and Q (extends P) calling G.m through
# invoke-super, which ART selects from Q's direct superclass P.
.class public Lt/G;
.super Ljava/lang/Object;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public m()Ljava/lang/String;
    .registers 2
    const-string v0, "G"
    return-object v0
.end method
