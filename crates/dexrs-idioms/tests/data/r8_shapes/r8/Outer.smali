.class public Lr8/Outer;
.super Ljava/lang/Object;

.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lr8/Outer$In;,
        Lr8/Outer$Leak;
    }
.end annotation

.field public v:I

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public make()Lr8/Outer$In;
    .registers 2
    new-instance v0, Lr8/Outer$In;
    invoke-direct {v0, p0}, Lr8/Outer$In;-><init>(Lr8/Outer;)V
    return-object v0
.end method

.method public leak()Lr8/Outer$Leak;
    .registers 2
    new-instance v0, Lr8/Outer$Leak;
    invoke-direct {v0, p0}, Lr8/Outer$Leak;-><init>(Lr8/Outer;)V
    return-object v0
.end method
