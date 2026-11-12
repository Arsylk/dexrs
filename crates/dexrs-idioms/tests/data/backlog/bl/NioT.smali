.class public Lbl/NioT;
.super Ljava/lang/Object;

.field public n:I

# Two constructors of one arity. NioT(int), first in declaration order (DEX sorts the
# prototypes), declares a checked exception (its body raises it): the stub rule must take
# NioT(String).
.method public constructor <init>(I)V
    .registers 3
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    if-gez p1, :ok
    new-instance v0, Ljava/io/IOException;
    invoke-direct {v0}, Ljava/io/IOException;-><init>()V
    throw v0
    :ok
    iput p1, p0, Lbl/NioT;->n:I
    return-void
.end method

.method public constructor <init>(Ljava/lang/String;)V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method
