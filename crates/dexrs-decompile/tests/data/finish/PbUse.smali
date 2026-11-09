# See Pb.smali: names the anonymous class t/Pb$1 by a field type and a cast.
.class public Lt/PbUse;
.super Ljava/lang/Object;
.source "SourceFile"

.field public r:Lt/Pb$1;

.method public constructor <init>()V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    invoke-static {}, Lt/Pb;->m()Ljava/lang/Runnable;
    move-result-object v0
    check-cast v0, Lt/Pb$1;
    iput-object v0, p0, Lt/PbUse;->r:Lt/Pb$1;
    return-void
.end method
