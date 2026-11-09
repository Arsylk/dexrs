# See Pb.smali: names the anonymous class t/Pc$1 by a field type and a cast.
.class public Lt/PcUse;
.super Ljava/lang/Object;
.source "SourceFile"

.field public r:Lt/Pc$1;

.method public constructor <init>()V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    const-string v0, "x"
    invoke-static {v0}, Lt/Pc;->m(Ljava/lang/String;)Ljava/lang/Runnable;
    move-result-object v0
    check-cast v0, Lt/Pc$1;
    iput-object v0, p0, Lt/PcUse;->r:Lt/Pc$1;
    return-void
.end method
