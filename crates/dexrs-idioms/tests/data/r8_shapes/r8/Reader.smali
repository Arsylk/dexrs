.class public Lr8/Reader;
.super Ljava/lang/Object;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public static read(Lr8/Base;)I
    .registers 2
    check-cast p0, Lr8/Outer$Leak;
    iget-object v0, p0, Lr8/Outer$Leak;->b:Lr8/Outer;
    iget v0, v0, Lr8/Outer;->v:I
    return v0
.end method
