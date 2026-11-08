.class public Lr8/Q;
.super Ljava/lang/Object;

.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lr8/Q$In;,
        Lr8/Q$Sub;,
        Lr8/Q$Sub2;
    }
.end annotation

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public make()Lr8/Q$In;
    .registers 2
    new-instance v0, Lr8/Q$In;
    invoke-direct {v0, p0}, Lr8/Q$In;-><init>(Lr8/Q;)V
    return-object v0
.end method
