.class public Lr8/PO;
.super Ljava/lang/Object;

# An outer class whose inner class PO$In (outer field renamed `a`) is created and extended
# from other units (PMaker, PSub): the plan's table decides once that it is inner.

.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lr8/PO$In;
    }
.end annotation

.field public v:I

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public make()Lr8/PO$In;
    .registers 3
    new-instance v0, Lr8/PO$In;
    const/4 v1, 0x2
    invoke-direct {v0, p0, v1}, Lr8/PO$In;-><init>(Lr8/PO;I)V
    return-object v0
.end method
