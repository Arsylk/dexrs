.class public final Lr8/SetOf;
.super Ljava/util/AbstractSet;

# A store before AbstractSet(), whose chain (AbstractCollection(), Object()) keeps this to
# itself; the class overrides size() and iterator().

.field public final items:Ljava/util/List;

.method public constructor <init>(Ljava/util/List;)V
    .registers 2
    iput-object p1, p0, Lr8/SetOf;->items:Ljava/util/List;
    invoke-direct {p0}, Ljava/util/AbstractSet;-><init>()V
    return-void
.end method

.method public final iterator()Ljava/util/Iterator;
    .registers 2
    iget-object v0, p0, Lr8/SetOf;->items:Ljava/util/List;
    invoke-interface {v0}, Ljava/util/List;->iterator()Ljava/util/Iterator;
    move-result-object v0
    return-object v0
.end method

.method public final size()I
    .registers 2
    iget-object v0, p0, Lr8/SetOf;->items:Ljava/util/List;
    invoke-interface {v0}, Ljava/util/List;->size()I
    move-result v0
    return v0
.end method
