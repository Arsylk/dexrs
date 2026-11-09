.class public final Lr8/Gk$A;
.super Ljava/lang/Object;

# mobywatel u0.k2$a: `final synthetic d: Gk<S>`, stored before Object(), the other fields
# after it; its own inner class Gk$A$B (u0.k2$a$a) reads `d` through its outer field.

.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lr8/Gk;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x11
    name = "A"
.end annotation

.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lr8/Gk$A$B;
    }
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "<T:",
        "Ljava/lang/Object;",
        ">",
        "Ljava/lang/Object;"
    }
.end annotation

.field private final b:Ljava/lang/String;

.field private final c:Ljava/lang/Object;

.field final synthetic d:Lr8/Gk;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "Lr8/Gk<",
            "TS;>;"
        }
    .end annotation
.end field

.method public constructor <init>(Lr8/Gk;Ljava/lang/String;)V
    .registers 4
    iput-object p1, p0, Lr8/Gk$A;->d:Lr8/Gk;
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput-object p2, p0, Lr8/Gk$A;->b:Ljava/lang/String;
    const/4 p1, 0x0
    iput-object p1, p0, Lr8/Gk$A;->c:Ljava/lang/Object;
    return-void
.end method

.method public final b()Ljava/lang/Object;
    .registers 2
    new-instance v0, Lr8/Gk$A$B;
    invoke-direct {v0, p0}, Lr8/Gk$A$B;-><init>(Lr8/Gk$A;)V
    return-object v0
.end method

.method public final s()Ljava/lang/Object;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Ljava/lang/Object;"
        }
    .end annotation
    iget-object v0, p0, Lr8/Gk$A;->d:Lr8/Gk;
    iget-object v0, v0, Lr8/Gk;->s:Ljava/lang/Object;
    return-object v0
.end method
