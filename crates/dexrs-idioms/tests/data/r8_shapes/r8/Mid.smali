.class public Lr8/Mid;
.super Lr8/Base;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Lr8/Base;-><init>()V
    return-void
.end method

.method public init()V
    .registers 2
    instance-of v0, p0, Lr8/Leaf;
    if-eqz v0, :done
    check-cast p0, Lr8/Leaf;
    iget-object v0, p0, Lr8/Leaf;->f:Ljava/lang/String;
    sput-object v0, Lr8/Reg;->seen:Ljava/lang/String;
    :done
    return-void
.end method
