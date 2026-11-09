.class public final Lr8/Gk$A$B;
.super Ljava/lang/Object;

# mobywatel u0.k2$a$a: an inner class of Gk$A reading Gk$A's outer field through its own
# (`this.e.d.s`, `A.this.d.s` in the source, `Gk.this.s` once both are inner).

.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lr8/Gk$A;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x11
    name = "B"
.end annotation

.field final synthetic e:Lr8/Gk$A;

.method public constructor <init>(Lr8/Gk$A;)V
    .registers 2
    iput-object p1, p0, Lr8/Gk$A$B;->e:Lr8/Gk$A;
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public final t()Ljava/lang/Object;
    .registers 2
    iget-object v0, p0, Lr8/Gk$A$B;->e:Lr8/Gk$A;
    iget-object v0, v0, Lr8/Gk$A;->d:Lr8/Gk;
    iget-object v0, v0, Lr8/Gk;->s:Ljava/lang/Object;
    return-object v0
.end method
