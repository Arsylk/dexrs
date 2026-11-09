.class public final Lr8/MT;
.super Lr8/MTB;

# mobywatel MaterialToolbar.<init>(Context, AttributeSet, int): a value read before
# super(..) (here the static final J7.a) that the code after the call reads again: it stays
# a variable (refused), never moved into the argument alone.

.field public final k:Ljava/lang/Object;

.method public constructor <init>()V
    .registers 3
    sget-object v0, Lr8/J7;->a:Lr8/J7;
    const/4 v1, 0x1
    invoke-direct {p0, v0, v1}, Lr8/MTB;-><init>(Ljava/lang/Object;I)V
    iput-object v0, p0, Lr8/MT;->k:Ljava/lang/Object;
    return-void
.end method
