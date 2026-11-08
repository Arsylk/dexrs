.class public final Lr8/Outer$In;
.super Ljava/lang/Object;

.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lr8/Outer;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x11
    name = "In"
.end annotation

.field public final synthetic b:Lr8/Outer;

.method public constructor <init>(Lr8/Outer;)V
    .registers 2
    iput-object p1, p0, Lr8/Outer$In;->b:Lr8/Outer;
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public get()I
    .registers 2
    iget-object v0, p0, Lr8/Outer$In;->b:Lr8/Outer;
    iget v0, v0, Lr8/Outer;->v:I
    return v0
.end method
