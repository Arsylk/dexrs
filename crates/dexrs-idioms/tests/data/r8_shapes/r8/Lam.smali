.class public abstract Lr8/Lam;
.super Ljava/lang/Object;

.field private final arity:I

.method public constructor <init>(I)V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput p1, p0, Lr8/Lam;->arity:I
    return-void
.end method

.method public getArity()I
    .registers 2
    iget v0, p0, Lr8/Lam;->arity:I
    return v0
.end method

.method public abstract call()Ljava/lang/Object;
.end method
