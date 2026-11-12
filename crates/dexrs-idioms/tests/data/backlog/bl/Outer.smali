.class public Lbl/Outer;
.super Ljava/lang/Object;

.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lbl/Outer$In;,
        Lbl/Outer$NoCtorInner;
    }
.end annotation

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public make()Lbl/Outer$In;
    .registers 3
    new-instance v0, Lbl/Outer$In;
    const/4 v1, 0x5
    invoke-direct {v0, p0, v1}, Lbl/Outer$In;-><init>(Lbl/Outer;I)V
    return-object v0
.end method
