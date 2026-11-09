# Names the anonymous class t/Ao$1 by a field type and a cast (R8's type strengthening).
.class public Lt/AoUse;
.super Ljava/lang/Object;
.source "SourceFile"

.field public r:Lt/Ao$1;

.method public constructor <init>()V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    invoke-static {}, Lt/Ao;->m()Ljava/lang/Runnable;
    move-result-object v0
    check-cast v0, Lt/Ao$1;
    iput-object v0, p0, Lt/AoUse;->r:Lt/Ao$1;
    return-void
.end method
