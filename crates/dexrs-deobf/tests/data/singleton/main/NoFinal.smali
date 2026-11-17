.class public final Lsg/NoFinal;
.super Ljava/lang/Object;

# Not final, Twice: stored again outside <clinit>; Used: the object has another use; Later:
# its array argument is written after the call; Order: <clinit> calls g, which reads I.

.field static I:Lsg/NoFinal;
.field final n:I

.method static constructor <clinit>()V
    .registers 2
    new-instance v0, Lsg/NoFinal;
    const/4 v1, 0x7
    invoke-direct {v0, v1}, Lsg/NoFinal;-><init>(I)V
    sput-object v0, Lsg/NoFinal;->I:Lsg/NoFinal;
    return-void
.end method

.method constructor <init>(I)V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput p1, p0, Lsg/NoFinal;->n:I
    return-void
.end method
